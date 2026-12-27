//! A Parquet file read into a table's cells and written back.
//!
//! A cell's words say the whole of its value, so the file goes both ways
//! through the same table a CSV does: a number with every figure it has, a
//! time to its last fraction, bytes as hex, a list or a struct as JSON. A
//! missing value is an empty cell and an empty text one written `""`.
//!
//! What the words do not say is kept beside them (`Shape`): each column's
//! type, the codec, the size of the row groups and what another program
//! wrote about the file. A column goes back in the type it had. Where a
//! cell says something its type cannot hold, the column is written in one
//! that can, and the save says so; nothing typed is refused or dropped.
//!
//! A file that cannot come back whole (more rows than are read, bytes too
//! many to spell out, a type with no way back) says so in `Shape::whole`,
//! and is never written over.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use ::parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions, ParquetRecordBatchReaderBuilder};
use ::parquet::arrow::arrow_writer::ArrowWriterOptions;
use ::parquet::arrow::{ArrowSchemaConverter, ArrowWriter};
use ::parquet::basic::{Compression, ConvertedType, LogicalType, Type as Physical};
use ::parquet::file::metadata::KeyValue;
use ::parquet::file::properties::WriterProperties;
use ::parquet::schema::types::{SchemaDescriptor, Type};
use arrow_array::cast::AsArray as _;
use arrow_array::timezone::Tz;
use arrow_array::types::*;
use arrow_array::{new_null_array, Array, ArrayRef, BinaryArray, BooleanArray, LargeStringArray, PrimitiveArray, RecordBatch, RecordBatchOptions, StringArray};
use arrow_cast::display::{ArrayFormatter, FormatOptions};
use arrow_cast::parse::{parse_decimal, string_to_datetime, Parser};
use arrow_json::writer::{make_encoder, NullableEncoder};
use arrow_json::EncoderOptions;
use arrow_schema::{DataType, Field, FieldRef, Schema, TimeUnit};

use crate::table::Table;

/// Whether these are read here.
pub const HERE: bool = true;

/// What a file's cells do not say of it.
#[derive(Debug, Clone)]
pub struct Shape {
    fields: Vec<FieldRef>,
    kinds: Vec<String>,
    /// Whether a column holds an empty text and no missing one: alone in a
    /// table, the two are written alike.
    empties: Vec<bool>,
    parquet: Arc<SchemaDescriptor>,
    meta: Vec<KeyValue>,
    codec: Compression,
    group: usize,
    /// How many rows the file has.
    pub total: usize,
    /// Whether its cells say all that is in it, so it can be written over.
    pub whole: bool,
}

impl Shape {
    /// What one of the file's columns holds, in a word.
    pub fn kind(&self, col: u32) -> &str {
        self.kinds.get(col as usize).map_or("", String::as_str)
    }
}

/// A file as it was read: its columns' names are the table's first row.
#[derive(Clone)]
pub struct Read {
    pub table: Table,
    pub shape: Shape,
}

/// A column written in another type than it had, since a cell in it says
/// `value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Widened {
    pub col: usize,
    /// Which of the file's columns it was read from.
    pub of: Option<u32>,
    pub name: String,
    pub value: String,
    pub was: String,
    pub now: String,
}

/// The most bytes of plain bytes (pictures kept in a column, most often)
/// that are spelled out as hex, which is twice as long.
const BYTES_MOST: i64 = 64 << 20;

/// How many rows are turned at a time.
const CHUNK: usize = 16_384;

/// What a column holds, in a word: its meaning where the file gives one
/// (a string, a date), else how it is stored.
fn kind(of: &Type) -> String {
    let info = of.get_basic_info();
    if let Some(logical) = info.logical_type_ref() {
        let word = match logical {
            LogicalType::String | LogicalType::Enum | LogicalType::Json => "string".to_string(),
            LogicalType::Uuid => "uuid".into(),
            LogicalType::Date => "date".into(),
            LogicalType::Time { .. } => "time".into(),
            LogicalType::Timestamp { .. } => "timestamp".into(),
            LogicalType::Decimal(d) => format!("decimal({},{})", d.precision, d.scale),
            LogicalType::Integer(i) => format!("{}int{}", if i.is_signed { "" } else { "u" }, i.bit_width),
            LogicalType::List => "list".into(),
            LogicalType::Map => "map".into(),
            LogicalType::Float16 => "float16".into(),
            _ => String::new(),
        };
        if !word.is_empty() {
            return word;
        }
    }
    match info.converted_type() {
        ConvertedType::UTF8 | ConvertedType::ENUM | ConvertedType::JSON => return "string".into(),
        ConvertedType::DATE => return "date".into(),
        ConvertedType::TIME_MILLIS | ConvertedType::TIME_MICROS => return "time".into(),
        ConvertedType::TIMESTAMP_MILLIS | ConvertedType::TIMESTAMP_MICROS => return "timestamp".into(),
        ConvertedType::DECIMAL => return "decimal".into(),
        ConvertedType::LIST => return "list".into(),
        ConvertedType::MAP | ConvertedType::MAP_KEY_VALUE => return "map".into(),
        _ => {}
    }
    if !of.is_primitive() {
        return "struct".into();
    }
    match of.get_physical_type() {
        Physical::BOOLEAN => "bool",
        Physical::INT32 => "int32",
        Physical::INT64 => "int64",
        Physical::INT96 => "timestamp",
        Physical::FLOAT => "float",
        Physical::DOUBLE => "double",
        Physical::BYTE_ARRAY | Physical::FIXED_LEN_BYTE_ARRAY => "bytes",
    }
    .into()
}

/// The same, of a type a column was given here.
fn kind_now(of: &DataType) -> &'static str {
    match of {
        DataType::Boolean => "bool",
        DataType::Int64 => "int64",
        DataType::Float64 => "double",
        DataType::Decimal128(..) => "decimal",
        DataType::Date32 => "date",
        DataType::Timestamp(..) => "timestamp",
        _ => "string",
    }
}

// -- reading

/// How a value is put in words.
enum Words<'a> {
    Text(&'a StringArray),
    LongText(&'a LargeStringArray),
    Said(ArrayFormatter<'a>),
    /// A day or a moment: one no four figures say the year of cannot be
    /// read back.
    Dated(ArrayFormatter<'a>),
    Hex(ArrayFormatter<'a>),
    Uuid(ArrayFormatter<'a>),
    Json(NullableEncoder<'a>),
    /// Only how many bytes there are.
    Heavy(ArrayFormatter<'a>),
}

const FORMAT: FormatOptions<'static> = FormatOptions::new()
    .with_display_error(false)
    .with_date_format(Some("%Y-%m-%d"))
    .with_datetime_format(Some("%Y-%m-%d %H:%M:%S%.f"))
    .with_timestamp_format(Some("%Y-%m-%d %H:%M:%S%.f"))
    .with_timestamp_tz_format(Some("%Y-%m-%d %H:%M:%S%.f%:z"))
    .with_time_format(Some("%H:%M:%S%.f"));

/// The type under a dictionary.
fn plain(of: &DataType) -> &DataType {
    match of {
        DataType::Dictionary(_, value) => value,
        of => of,
    }
}

fn is_text(of: &DataType) -> bool {
    matches!(plain(of), DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View)
}

fn is_bytes(of: &DataType) -> bool {
    matches!(plain(of), DataType::Binary | DataType::LargeBinary | DataType::BinaryView | DataType::FixedSizeBinary(_))
}

fn is_uuid(field: &Field) -> bool {
    field.extension_type_name() == Some("arrow.uuid") && matches!(field.data_type(), DataType::FixedSizeBinary(16))
}

/// Whether `values` turns words back into a type by itself.
fn is_plain(of: &DataType) -> bool {
    use DataType::*;
    let of = plain(of);
    is_text(of)
        || is_bytes(of)
        || matches!(of, Null | Boolean | Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 | UInt64 | Float16 | Float32 | Float64 | Decimal32(..) | Decimal64(..) | Decimal128(..) | Decimal256(..) | Date32 | Date64 | Time32(_) | Time64(_) | Timestamp(..) | Duration(_))
}

fn json_options() -> EncoderOptions {
    EncoderOptions::default().with_explicit_nulls(true)
}

impl<'a> Words<'a> {
    fn of(field: &'a FieldRef, array: &'a dyn Array, heavy: bool, options: &'a EncoderOptions) -> Result<Words<'a>, String> {
        let bad = |e: arrow_schema::ArrowError| e.to_string();
        let said = || ArrayFormatter::try_new(array, &FORMAT).map_err(bad);
        Ok(match field.data_type() {
            DataType::Utf8 => Words::Text(array.as_string()),
            DataType::LargeUtf8 => Words::LongText(array.as_string()),
            _ if heavy => Words::Heavy(said()?),
            _ if is_uuid(field) => Words::Uuid(said()?),
            of if is_bytes(of) => Words::Hex(said()?),
            of if matches!(plain(of), DataType::Date32 | DataType::Date64 | DataType::Timestamp(..)) => Words::Dated(said()?),
            of if is_plain(of) => Words::Said(said()?),
            _ => Words::Json(make_encoder(field, array, options).map_err(bad)?),
        })
    }

    /// The value's words put into `out`. Whether they say all of it.
    fn put(&mut self, row: usize, out: &mut String) -> bool {
        let from = out.len();
        match self {
            Words::Text(a) => out.push_str(a.value(row)),
            Words::LongText(a) => out.push_str(a.value(row)),
            Words::Said(f) => return f.value(row).write(out).is_ok(),
            Words::Dated(f) => {
                let said = f.value(row).write(out).is_ok();
                let bytes = &out.as_bytes()[from..];
                return said && bytes.first().is_some_and(u8::is_ascii_digit) && bytes.get(4) == Some(&b'-');
            }
            Words::Hex(f) => {
                out.push_str("0x");
                return f.value(row).write(out).is_ok();
            }
            Words::Uuid(f) => {
                let said = f.value(row).write(out).is_ok();
                for at in [20, 16, 12, 8] {
                    if out.len() - from >= 32 {
                        out.insert(from + at, '-');
                    }
                }
                return said;
            }
            Words::Json(e) => {
                let mut bytes = Vec::new();
                e.encode(row, &mut bytes);
                out.push_str(&String::from_utf8_lossy(&bytes));
            }
            Words::Heavy(f) => {
                let hex = f.value(row).try_to_string().unwrap_or_default();
                let _ = write!(out, "{} bytes", hex.len() / 2);
                return false;
            }
        }
        true
    }
}

/// A cell put after the ones before it, in quotes where it must be.
fn put_cell(text: &mut String, cell: &str) {
    let must = cell.is_empty() || cell.contains([',', '"', '\n', '\r']) || cell.starts_with(' ') || cell.ends_with(' ');
    if !must {
        return text.push_str(cell);
    }
    text.push('"');
    text.push_str(&cell.replace('"', "\"\""));
    text.push('"');
}

/// The fields as they are best read: an old time of 96 bits to the
/// microsecond, which the years a nanosecond cannot reach are written in
/// too, and a word from a fixed set as the word it is.
fn better(fields: &[FieldRef], parquet: &SchemaDescriptor) -> Option<Schema> {
    let root = parquet.root_schema().get_fields();
    let mut any = false;
    let now: Vec<FieldRef> = fields
        .iter()
        .zip(root)
        .map(|(field, of)| {
            if !of.is_primitive() {
                return field.clone();
            }
            let info = of.get_basic_info();
            let is_enum = matches!(info.logical_type_ref(), Some(LogicalType::Enum)) || info.converted_type() == ConvertedType::ENUM;
            let to = match field.data_type() {
                DataType::Timestamp(TimeUnit::Nanosecond, tz) if of.get_physical_type() == Physical::INT96 => DataType::Timestamp(TimeUnit::Microsecond, tz.clone()),
                DataType::Binary if is_enum => DataType::Utf8,
                _ => return field.clone(),
            };
            any = true;
            Arc::new(field.as_ref().clone().with_data_type(to))
        })
        .collect();
    any.then(|| Schema::new(now))
}

/// The file at `path` with its first `most` rows.
pub fn read(path: &Path, most: usize) -> Result<Read, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    read_from(file, most)
}

fn read_from<T: ::parquet::file::reader::ChunkReader + 'static>(file: T, most: usize) -> Result<Read, String> {
    let bad = |e: ::parquet::errors::ParquetError| e.to_string();
    let mut meta = ArrowReaderMetadata::load(&file, ArrowReaderOptions::new()).map_err(bad)?;
    if let Some(schema) = better(meta.schema().fields(), meta.parquet_schema()) {
        let options = ArrowReaderOptions::new().with_schema(Arc::new(schema));
        if let Ok(again) = ArrowReaderMetadata::try_new(meta.metadata().clone(), options) {
            meta = again;
        }
    }
    let about = meta.metadata().clone();
    let fields: Vec<FieldRef> = meta.schema().fields().iter().cloned().collect();
    let parquet = about.file_metadata().schema_descr_ptr();
    let kinds: Vec<String> = parquet.root_schema().get_fields().iter().zip(&fields).map(|(f, a)| if matches!(a.data_type(), DataType::Duration(_)) { "duration".into() } else { kind(f) }).collect();
    let total = about.file_metadata().num_rows().max(0) as usize;
    let groups = about.row_groups();
    let codec = groups.first().and_then(|g| g.columns().first()).map_or(Compression::SNAPPY, |c| match c.compression() {
        Compression::LZ4 => Compression::LZ4_RAW,
        Compression::LZO => Compression::SNAPPY,
        codec => codec,
    });
    // How many bytes each column of bytes takes, by the field it is under.
    let mut weighs = vec![0i64; fields.len()];
    for group in groups {
        for (leaf, col) in group.columns().iter().enumerate() {
            weighs[parquet.get_column_root_idx(leaf)] += col.uncompressed_size();
        }
    }
    let heavy: Vec<bool> = fields.iter().zip(&weighs).map(|(f, w)| is_bytes(f.data_type()) && *w > BYTES_MOST).collect();

    let mut text = String::new();
    for (c, field) in fields.iter().enumerate() {
        if c > 0 {
            text.push(',');
        }
        put_cell(&mut text, field.name());
    }
    text.push('\n');
    let mut whole = total <= most;
    let (mut nulls, mut blanks) = (vec![false; fields.len()], vec![false; fields.len()]);
    let options = json_options();
    let mut cell = String::new();
    let batches = ParquetRecordBatchReaderBuilder::new_with_metadata(file, meta).with_batch_size(CHUNK).with_limit(most).build().map_err(bad)?;
    for batch in batches {
        let batch = batch.map_err(|e| e.to_string())?;
        // What only JSON says is read back here and now.
        for (field, array) in fields.iter().zip(batch.columns()).filter(|(f, _)| !is_plain(f.data_type())) {
            whole = whole && comes_back(field, array, &options);
        }
        // A stretch of time is the count it is kept as.
        let columns: Vec<ArrayRef> = batch.columns().iter().map(|a| if matches!(a.data_type(), DataType::Duration(_)) { arrow_cast::cast(a, &DataType::Int64).unwrap_or_else(|_| a.clone()) } else { a.clone() }).collect();
        let mut words = fields.iter().zip(&columns).zip(&heavy).map(|((f, a), h)| Words::of(f, a.as_ref(), *h, &options)).collect::<Result<Vec<_>, _>>()?;
        for row in 0..batch.num_rows() {
            let from = text.len();
            for (c, words) in words.iter_mut().enumerate() {
                if c > 0 {
                    text.push(',');
                }
                let array = batch.column(c);
                if array.is_null(row) || matches!(array.data_type(), DataType::Null) || array.as_any_dictionary_opt().is_some_and(|d| d.values().is_empty()) {
                    nulls[c] = true;
                    continue;
                }
                cell.clear();
                whole &= words.put(row, &mut cell);
                blanks[c] |= cell.is_empty();
                put_cell(&mut text, &cell);
            }
            // A row is never a line with nothing on it.
            if text.len() == from {
                text.push_str("\"\"");
            }
            text.push('\n');
        }
    }
    if fields.is_empty() {
        text.clear();
    }
    let meta = about.file_metadata().key_value_metadata().into_iter().flatten().filter(|kv| kv.key != ::parquet::arrow::ARROW_SCHEMA_META_KEY).cloned().collect();
    let shape = Shape {
        kinds,
        empties: nulls.iter().zip(&blanks).map(|(n, b)| *b && !*n).collect(),
        parquet,
        meta,
        codec,
        group: groups.first().map_or(0, |g| g.num_rows().max(0) as usize),
        total,
        whole,
        fields,
    };
    Ok(Read { table: Table::new(text, ','), shape })
}

/// Whether what JSON says of these values is read back as the same ones.
fn comes_back(field: &FieldRef, array: &ArrayRef, options: &EncoderOptions) -> bool {
    let Ok(mut words) = make_encoder(field, array.as_ref(), options) else { return false };
    let said: Vec<Option<Cow<str>>> = (0..array.len())
        .map(|row| {
            (!array.is_null(row)).then(|| {
                let mut out = Vec::new();
                words.encode(row, &mut out);
                Cow::Owned(String::from_utf8_lossy(&out).into_owned())
            })
        })
        .collect();
    values(&said, field).is_ok_and(|back| back.as_ref() == array.as_ref())
}

// -- writing

type Cell<'a> = Option<Cow<'a, str>>;

/// Words made into values of a type, or the first row whose words are none.
fn values(cells: &[Cell], field: &Field) -> Result<ArrayRef, usize> {
    use DataType::*;
    fn each<T: ArrowPrimitiveType>(cells: &[Cell], of: impl Fn(&str) -> Option<T::Native>) -> Result<PrimitiveArray<T>, usize> {
        let mut out = PrimitiveArray::<T>::builder(cells.len());
        for (row, cell) in cells.iter().enumerate() {
            match cell.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                None => out.append_null(),
                Some(cell) => out.append_value(of(cell).ok_or(row)?),
            }
        }
        Ok(out.finish())
    }
    macro_rules! parsed {
        ($t:ty) => {
            Arc::new(each::<$t>(cells, |c| c.parse().ok())?) as ArrayRef
        };
    }
    macro_rules! decimal {
        ($t:ty, $p:expr, $s:expr) => {
            Arc::new(each::<$t>(cells, |c| if *$s >= 0 && figures(c)?.1 <= *$s as usize { parse_decimal::<$t>(c, *$p, *$s).ok() } else { None })?.with_data_type(field.data_type().clone())) as ArrayRef
        };
    }
    macro_rules! moment {
        ($t:ty, $tz:expr, $of:expr) => {{
            let zone: Tz = $tz.as_deref().unwrap_or("+00:00").parse().map_err(|_| 0usize)?;
            Arc::new(each::<$t>(cells, |c| string_to_datetime(&zone, c).ok().and_then($of))?.with_data_type(field.data_type().clone())) as ArrayRef
        }};
    }
    // The type cast to from one that is parsed.
    let through = |by: &DataType| -> Result<ArrayRef, usize> {
        let array = values(cells, &Field::new("", by.clone(), true))?;
        arrow_cast::cast_with_options(&array, field.data_type(), &arrow_cast::CastOptions { safe: false, ..Default::default() }).map_err(|_| 0)
    };
    let texts = || cells.iter().map(|c| c.as_deref()).collect::<Vec<Option<&str>>>();
    Ok(match field.data_type() {
        Null => match cells.iter().position(|c| c.as_deref().is_some_and(|c| !c.is_empty())) {
            Some(row) => return Err(row),
            None => new_null_array(&Null, cells.len()),
        },
        Boolean => {
            let mut out = BooleanArray::builder(cells.len());
            for (row, cell) in cells.iter().enumerate() {
                match cell.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                    None => out.append_null(),
                    Some(c) if c.eq_ignore_ascii_case("true") => out.append_value(true),
                    Some(c) if c.eq_ignore_ascii_case("false") => out.append_value(false),
                    Some(_) => return Err(row),
                }
            }
            Arc::new(out.finish())
        }
        Int8 => parsed!(Int8Type),
        Int16 => parsed!(Int16Type),
        Int32 => parsed!(Int32Type),
        Int64 => parsed!(Int64Type),
        UInt8 => parsed!(UInt8Type),
        UInt16 => parsed!(UInt16Type),
        UInt32 => parsed!(UInt32Type),
        UInt64 => parsed!(UInt64Type),
        Float32 => parsed!(Float32Type),
        Float64 => parsed!(Float64Type),
        Float16 => through(&Float32)?,
        Decimal32(p, s) => decimal!(Decimal32Type, p, s),
        Decimal64(p, s) => decimal!(Decimal64Type, p, s),
        Decimal128(p, s) => decimal!(Decimal128Type, p, s),
        Decimal256(p, s) => decimal!(Decimal256Type, p, s),
        Date32 => Arc::new(each::<Date32Type>(cells, |c| dated(c).then(|| Date32Type::parse(c)).flatten())?),
        Date64 => Arc::new(each::<Date64Type>(cells, |c| string_to_datetime(&chrono::Utc, c).ok().map(|t| t.timestamp_millis()))?),
        Time32(TimeUnit::Second) => Arc::new(each::<Time32SecondType>(cells, Time32SecondType::parse)?),
        Time32(_) => Arc::new(each::<Time32MillisecondType>(cells, Time32MillisecondType::parse)?),
        Time64(TimeUnit::Microsecond) => Arc::new(each::<Time64MicrosecondType>(cells, Time64MicrosecondType::parse)?),
        Time64(_) => Arc::new(each::<Time64NanosecondType>(cells, Time64NanosecondType::parse)?),
        Timestamp(TimeUnit::Second, tz) => moment!(TimestampSecondType, tz, |t| Some(t.timestamp())),
        Timestamp(TimeUnit::Millisecond, tz) => moment!(TimestampMillisecondType, tz, |t| Some(t.timestamp_millis())),
        Timestamp(TimeUnit::Microsecond, tz) => moment!(TimestampMicrosecondType, tz, |t| Some(t.timestamp_micros())),
        Timestamp(TimeUnit::Nanosecond, tz) => moment!(TimestampNanosecondType, tz, |t| t.timestamp_nanos_opt()),
        Duration(_) => through(&Int64)?,
        Utf8 => Arc::new(StringArray::from(texts())),
        LargeUtf8 => Arc::new(LargeStringArray::from(texts())),
        Utf8View => through(&Utf8)?,
        of if is_bytes(of) && !matches!(of, Dictionary(..)) => {
            let bytes = cells.iter().enumerate().map(|(row, c)| c.as_deref().filter(|c| !c.is_empty()).map(|c| bytes(c).ok_or(row)).transpose()).collect::<Result<Vec<_>, _>>()?;
            if let FixedSizeBinary(n) = of {
                if let Some(row) = bytes.iter().position(|b| b.as_ref().is_some_and(|b| b.len() != *n as usize)) {
                    return Err(row);
                }
            }
            let array: BinaryArray = bytes.iter().map(|b| b.as_deref()).collect();
            arrow_cast::cast(&array, of).map_err(|_| 0usize)?
        }
        Dictionary(_, value) => through(value)?,
        _ => {
            // One line of JSON a row, under one name.
            let mut lines = String::new();
            for cell in cells {
                match cell.as_deref().filter(|c| !c.trim().is_empty()) {
                    Some(cell) => _ = writeln!(lines, "{{\"v\":{}}}", cell.replace(['\n', '\r'], " ")),
                    None => lines.push_str("{\"v\":null}\n"),
                }
            }
            let schema = Arc::new(Schema::new(vec![Field::new("v", field.data_type().clone(), true).with_metadata(field.metadata().clone())]));
            let mut decoder = arrow_json::ReaderBuilder::new(schema).with_batch_size(cells.len().max(1)).with_strict_mode(true).build_decoder().map_err(|_| 0usize)?;
            // Which row it was is found by asking of each alone.
            let first = |_| (cells.len() > 1).then(|| cells.iter().position(|c| values(std::slice::from_ref(c), field).is_err())).flatten().unwrap_or(0);
            let read = decoder.decode(lines.as_bytes()).map_err(first)?;
            let batch = decoder.flush().map_err(first)?;
            match batch.filter(|b| b.num_rows() == cells.len() && read == lines.len()) {
                Some(batch) => batch.column(0).clone(),
                None if cells.is_empty() => new_null_array(field.data_type(), 0),
                None => return Err(first(arrow_schema::ArrowError::ComputeError(String::new()))),
            }
        }
    })
}

/// Hex, with or without its `0x` and the lines of a UUID.
fn bytes(cell: &str) -> Option<Vec<u8>> {
    let hex: Vec<u8> = cell.trim().trim_start_matches("0x").bytes().filter(|b| *b != b'-').collect();
    let one = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    (hex.len() % 2 == 0).then(|| hex.chunks(2).map(|p| Some(one(p[0])? << 4 | one(p[1])?)).collect()).flatten()
}

/// How many figures a plain number has before its point and after it,
/// noughts at the end left out.
fn figures(cell: &str) -> Option<(usize, usize)> {
    let bare = cell.strip_prefix(['-', '+']).unwrap_or(cell);
    let (whole, part) = bare.split_once('.').unwrap_or((bare, ""));
    let all = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    (all(whole) && all(part) && !(whole.is_empty() && part.is_empty())).then(|| (whole.trim_start_matches('0').len(), part.trim_end_matches('0').len()))
}

/// Whether a cell says a day, and no more: 2026-12-23.
fn dated(cell: &str) -> bool {
    let b = cell.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-' && b.iter().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

/// The type that holds all a column says, for one the file did not have or
/// whose own does not. A number with noughts before it is a code, and text.
fn holding<'a>(cells: impl Iterator<Item = Cow<'a, str>>, exact: bool) -> DataType {
    let (mut any, mut bools, mut ints, mut wide, mut floats, mut decimals, mut days, mut times) = (false, true, true, false, true, true, true, true);
    let (mut whole, mut part) = (0, 0);
    for cell in cells {
        let c = cell.trim();
        if c.is_empty() {
            continue;
        }
        any = true;
        bools = bools && (c.eq_ignore_ascii_case("true") || c.eq_ignore_ascii_case("false"));
        let digits = c.strip_prefix('-').unwrap_or(c);
        let code = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
        if ints || floats || decimals {
            let int = c.parse::<i64>().ok().filter(|_| !code && !c.starts_with('+'));
            ints = ints && int.is_some();
            wide = wide || int.is_some_and(|n| n.unsigned_abs() > 1 << 53);
            floats = floats && !code && c.parse::<f64>().is_ok();
            match figures(c).filter(|_| !code) {
                Some((a, b)) => (whole, part) = (whole.max(a), part.max(b)),
                None => decimals = false,
            }
        }
        days = days && dated(c) && Date32Type::parse(c).is_some();
        times = times && c.len() >= 10 && c.as_bytes()[4] == b'-' && string_to_datetime(&chrono::Utc, c).is_ok();
        if !(bools || ints || floats || decimals || days || times) {
            return DataType::Utf8;
        }
    }
    let fits = decimals && whole + part <= 38;
    match () {
        _ if !any => DataType::Utf8,
        _ if bools => DataType::Boolean,
        _ if ints => DataType::Int64,
        _ if fits && (exact || wide) => DataType::Decimal128((whole + part).max(1) as u8, part as i8),
        _ if floats && !wide => DataType::Float64,
        _ if days => DataType::Date32,
        _ if times => DataType::Timestamp(TimeUnit::Microsecond, None),
        _ => DataType::Utf8,
    }
}

/// Why a table was not written: a column has to have another type.
enum Stop {
    /// This column, for what this row of the table says in it.
    At(usize, usize),
    Bad(String),
}

/// The table as a Parquet file, in the shape of the one it was read from
/// where it was, and the columns whose type had to change. Its first row
/// is the columns' names, where `head` says so.
pub fn write(table: &Table, head: bool, shape: Option<&Shape>) -> Result<(Vec<u8>, Vec<Widened>), String> {
    let cols = table.cols();
    let top = usize::from(head).min(table.rows());
    let named = table.row(0);
    let was = |c: usize| shape.and_then(|s| Some((s, table.origin(c)? as usize)).filter(|(s, o)| *o < s.fields.len()));
    let mut names: Vec<String> = (0..cols)
        .map(|c| match named.get(c).filter(|_| head) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => was(c).map_or_else(|| format!("column{}", c + 1), |(s, o)| s.fields[o].name().clone()),
        })
        .collect();
    // Two of one name cannot be told apart by what reads the file. Those it
    // had stay as they were.
    let mut seen: HashMap<String, usize> = HashMap::new();
    for c in 0..cols {
        let n = seen.entry(names[c].clone()).or_default();
        *n += 1;
        if *n > 1 && was(c).is_none_or(|(s, o)| *s.fields[o].name() != names[c]) {
            let name = (*n..).map(|n| format!("{}_{n}", names[c])).find(|name| !names.contains(name)).unwrap_or_default();
            names[c] = name;
        }
    }
    let column = |c: usize| (top..table.rows()).map(move |r| table.cell(r, c));
    let mut fields: Vec<FieldRef> = (0..cols)
        .map(|c| {
            Arc::new(match was(c) {
                Some((s, o)) => s.fields[o].as_ref().clone().with_name(&names[c]),
                None => Field::new(&names[c], holding(column(c), false), true),
            })
        })
        .collect();
    let mut widened: Vec<Widened> = Vec::new();
    loop {
        match attempt(table, top, &fields, shape) {
            Ok(bytes) => return Ok((bytes, widened)),
            Err(Stop::Bad(why)) => return Err(why),
            Err(Stop::At(c, row)) => {
                let field = fields[c].clone();
                let before = widened.iter().position(|w| w.col == c);
                let exact = matches!(plain(field.data_type()), DataType::Decimal32(..) | DataType::Decimal64(..) | DataType::Decimal128(..) | DataType::Decimal256(..));
                let mut to = if before.is_some() { DataType::Utf8 } else { holding(column(c), exact) };
                if to == *field.data_type() {
                    if to == DataType::Utf8 {
                        return Err(format!("column {}", names[c]));
                    }
                    to = DataType::Utf8;
                }
                // A category too many for the numbers its words are kept by.
                if is_text(field.data_type()) {
                    to = DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8));
                }
                match before {
                    Some(at) => widened[at].now = kind_now(&to).into(),
                    None if !is_text(field.data_type()) => {
                        let kind = was(c).map_or_else(|| kind_now(field.data_type()).to_string(), |(s, o)| s.kinds[o].clone());
                        widened.push(Widened { col: c, of: table.origin(c), name: names[c].clone(), value: table.cell(row, c).chars().take(60).collect(), was: kind, now: kind_now(&to).into() });
                    }
                    None => {}
                }
                fields[c] = Arc::new(Field::new(&names[c], to, true));
            }
        }
    }
}

/// The rows of one chunk as values, or the first cell that is none.
fn batch(table: &Table, rows: std::ops::Range<usize>, fields: &[FieldRef], empties: &[bool], schema: &Arc<Schema>) -> Result<RecordBatch, Stop> {
    let n = rows.len();
    let mut cols: Vec<Vec<Cell>> = fields.iter().map(|_| Vec::with_capacity(n)).collect();
    for row in rows.clone() {
        let mut cells = table.row_quoted(row).into_iter();
        for (c, col) in cols.iter_mut().enumerate() {
            // An empty text in quotes is one; with nothing written there
            // is no value, and one column alone cannot say which.
            let cell = cells.next().filter(|(said, quoted)| !said.is_empty() || (*quoted && (fields.len() > 1 || empties[c]))).map(|(said, _)| said);
            col.push(match cell {
                None if !fields[c].is_nullable() && is_text(fields[c].data_type()) => Some(Cow::Borrowed("")),
                cell => cell,
            });
        }
    }
    let made = cols
        .iter()
        .zip(fields)
        .enumerate()
        .map(|(c, (cells, field))| values(cells, field).map_err(|at| Stop::At(c, rows.start + at)))
        .collect::<Result<Vec<_>, _>>()?;
    RecordBatch::try_new_with_options(schema.clone(), made, &RecordBatchOptions::new().with_row_count(Some(n))).map_err(|e| Stop::Bad(e.to_string()))
}

fn attempt(table: &Table, top: usize, fields: &[FieldRef], shape: Option<&Shape>) -> Result<Vec<u8>, Stop> {
    let bad = |e: ::parquet::errors::ParquetError| Stop::Bad(e.to_string());
    let empties: Vec<bool> = (0..fields.len()).map(|c| shape.zip(table.origin(c)).is_some_and(|(s, o)| s.empties.get(o as usize) == Some(&true))).collect();
    // A value taken out of a column that had to have one: from now on it
    // may be missing.
    let bare = |c: usize| (top..table.rows()).any(|r| table.cell(r, c).trim().is_empty());
    let fields: Vec<FieldRef> = fields.iter().enumerate().map(|(c, f)| if !f.is_nullable() && !is_text(f.data_type()) && bare(c) { Arc::new(f.as_ref().clone().with_nullable(true)) } else { f.clone() }).collect();
    let schema = Arc::new(Schema::new(fields.clone()));
    let mut props = WriterProperties::builder().set_compression(shape.map_or(Compression::SNAPPY, |s| s.codec));
    if let Some(shape) = shape {
        props = props.set_key_value_metadata(Some(shape.meta.clone()).filter(|m| !m.is_empty()));
        if shape.group > 0 {
            props = props.set_max_row_group_row_count(Some(shape.group));
        }
    }
    let mut options = ArrowWriterOptions::new().with_properties(props.build());
    if let Some(same) = shape.filter(|s| fits(s, &schema)) {
        options = options.with_parquet_schema(same.parquet.as_ref().clone());
    }
    let mut out = ArrowWriter::try_new_with_options(Vec::new(), schema.clone(), options).map_err(bad)?;
    // As many chunks at once as there are cores to turn them.
    let at_once = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let mut from = top;
    while from < table.rows() {
        let parts: Vec<_> = (0..at_once).map(|i| from + i * CHUNK).take_while(|a| *a < table.rows()).map(|a| a..(a + CHUNK).min(table.rows())).collect();
        from = parts.last().map_or(table.rows(), |p| p.end);
        let made: Vec<Result<RecordBatch, Stop>> = std::thread::scope(|scope| {
            let jobs: Vec<_> = parts.into_iter().map(|rows| scope.spawn(|| batch(table, rows, &fields, &empties, &schema))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err(Stop::Bad(String::new())))).collect()
        });
        for batch in made {
            out.write(&batch?).map_err(bad)?;
        }
    }
    out.into_inner().map_err(bad)
}

/// Whether the file's own schema still says what is written: the same
/// columns under the same names, each kept as it was. It says more than
/// the one made anew, such as that a word is one of a fixed set.
fn fits(shape: &Shape, now: &Schema) -> bool {
    let same = now.fields().len() == shape.fields.len() && now.fields().iter().zip(&shape.fields).all(|(a, b)| a == b);
    let Some(made) = same.then(|| ArrowSchemaConverter::new().convert(now).ok()).flatten() else { return false };
    let was = &shape.parquet;
    // A decimal is kept three ways, and the writer knows them all.
    let decimal = |c: &::parquet::schema::types::ColumnDescriptor| c.converted_type() == ConvertedType::DECIMAL && c.physical_type() != Physical::BYTE_ARRAY;
    made.num_columns() == was.num_columns() && made.columns().iter().zip(was.columns()).all(|(a, b)| ((a.physical_type() == b.physical_type() && a.type_length() == b.type_length()) || (decimal(a) && decimal(b))) && a.max_def_level() == b.max_def_level() && a.max_rep_level() == b.max_rep_level())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/parquet")
    }

    /// Everything in a file, a batch.
    fn all(bytes: Vec<u8>) -> Vec<RecordBatch> {
        ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::from(bytes)).unwrap().with_batch_size(1 << 20).build().unwrap().map(Result::unwrap).collect()
    }

    /// Every sample written back untouched has every value, type, codec and
    /// word about it that it had.
    #[test]
    fn a_file_nobody_touched_comes_back_the_same() {
        let mut seen = 0;
        for file in std::fs::read_dir(samples()).unwrap().flatten() {
            let path = file.path();
            let bytes = std::fs::read(&path).unwrap();
            let read = read(&path, usize::MAX).unwrap();
            assert!(read.shape.whole, "{path:?}");
            let (out, widened) = write(&read.table, true, Some(&read.shape)).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert_eq!(widened, [], "{path:?}");
            let (was, now) = (all(bytes.clone()), all(out.clone()));
            assert_eq!(was.len(), now.len(), "{path:?}");
            for (a, b) in was.iter().zip(&now) {
                assert_eq!(a.schema(), b.schema(), "{path:?}");
                for (c, field) in a.schema().fields().iter().enumerate() {
                    assert_eq!(a.column(c).as_ref(), b.column(c).as_ref(), "{path:?} {}", field.name());
                }
            }
            let about = |bytes: Vec<u8>| {
                let meta = ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::from(bytes)).unwrap().metadata().clone();
                (meta.row_groups().iter().filter(|g| g.num_rows() > 0).map(|g| (g.num_rows(), g.column(0).compression())).collect::<Vec<_>>(), meta.file_metadata().schema().clone())
            };
            let (was, now) = (about(bytes), about(out));
            assert_eq!(was.0.iter().map(|g| g.0).collect::<Vec<_>>(), now.0.iter().map(|g| g.0).collect::<Vec<_>>(), "{path:?}");
            assert_eq!(std::mem::discriminant(&was.0.first().map(|g| g.1)), std::mem::discriminant(&now.0.first().map(|g| g.1)));
            for (a, b) in was.1.get_fields().iter().zip(now.1.get_fields()) {
                assert_eq!(a, b, "{path:?}");
            }
            seen += 1;
        }
        assert!(seen > 6);
    }

    fn again(bytes: Vec<u8>) -> Read {
        read_from(bytes::Bytes::from(bytes), usize::MAX).unwrap()
    }

    /// What is typed is written in the column's type, a missing value and
    /// an empty text stay two things, and a type gives way only to what it
    /// cannot hold.
    #[test]
    fn a_change_keeps_the_types_that_hold_it() {
        let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int32, false), Field::new("word", DataType::Utf8, true), Field::new("price", DataType::Decimal128(9, 2), true), Field::new("day", DataType::Date32, true)]));
        let made = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(PrimitiveArray::<Int32Type>::from(vec![1, 2, 3])),
                Arc::new(StringArray::from(vec![Some(""), None, Some("007")])),
                Arc::new(PrimitiveArray::<Decimal128Type>::from(vec![Some(150), None, Some(-7)]).with_precision_and_scale(9, 2).unwrap()),
                Arc::new(PrimitiveArray::<Date32Type>::from(vec![Some(0), Some(20_000), None])),
            ],
        )
        .unwrap();
        let mut file = ArrowWriter::try_new(Vec::new(), schema, None).unwrap();
        file.write(&made).unwrap();
        let mut read = again(file.into_inner().unwrap());
        assert_eq!(read.table.text(), "n,word,price,day\n1,\"\",1.50,1970-01-01\n2,,,2024-10-04\n3,007,-0.07,\n");
        assert_eq!((0..4).map(|c| read.shape.kind(c)).collect::<Vec<_>>(), ["int32", "string", "decimal(9,2)", "date"]);
        // Fits: the types are what they were.
        read.table.set(vec![(1, 0, "40".into()), (2, 2, "9.9".into()), (2, 3, "2026-12-23".into()), (3, 1, String::new())]);
        let (out, wide) = write(&read.table, true, Some(&read.shape)).unwrap();
        assert_eq!(wide, []);
        assert_eq!(again(out).table.text(), "n,word,price,day\n40,\"\",1.50,1970-01-01\n2,,9.90,2026-12-23\n3,,-0.07,\n");
        // Does not fit: the column alone is another, and says why.
        read.table.set(vec![(1, 0, "4000000000".into()), (2, 2, "0.125".into()), (3, 3, "soon".into())]);
        let (out, mut wide) = write(&read.table, true, Some(&read.shape)).unwrap();
        wide.sort_by_key(|w| w.col);
        assert_eq!(wide.iter().map(|w| (w.name.as_str(), w.value.as_str(), w.was.as_str(), w.now.as_str())).collect::<Vec<_>>(), [("n", "4000000000", "int32", "int64"), ("price", "0.125", "decimal(9,2)", "decimal"), ("day", "soon", "date", "string")]);
        assert_eq!(again(out).table.text(), "n,word,price,day\n4000000000,\"\",1.500,1970-01-01\n2,,0.125,2026-12-23\n3,,-0.070,soon\n");
        // Taken back, so is the type.
        read.table.undo();
        assert_eq!(write(&read.table, true, Some(&read.shape)).unwrap().1, []);
        // A value taken out, a column put in and one renamed and moved.
        read.table.set(vec![(1, 0, String::new()), (0, 3, "when".into())]);
        read.table.insert_cols(1, 1, |r| vec![["new", "1.5", "2", ""][r].into()]);
        read.table.reorder_cols(&[4, 1, 0, 2, 3]);
        let (out, wide) = write(&read.table, true, Some(&read.shape)).unwrap();
        let back = again(out);
        assert_eq!(wide, []);
        assert_eq!((0..5).map(|c| back.shape.kind(c)).collect::<Vec<_>>(), ["date", "double", "int32", "string", "decimal(9,2)"]);
        assert_eq!(back.table.row_text(0), "when,new,n,word,price");
        assert_eq!(back.table.row_text(1), "1970-01-01,1.5,,\"\",1.50");
    }

    /// A table with no file behind it is given the types its words have.
    #[test]
    fn a_text_table_is_given_types() {
        let t = Table::new("id,code,x,ok,when,at,big,id\n1,007,1.5,true,2026-01-02,2026-01-02 03:04,9007199254740993.5,a\n2,010,2,FALSE,2026-02-03,2026-01-02T03:04:05Z,1,b\n", ',');
        let (out, wide) = write(&t, true, None).unwrap();
        assert_eq!(wide, []);
        let back = again(out);
        assert_eq!((0..8).map(|c| back.shape.kind(c)).collect::<Vec<_>>(), ["int64", "string", "double", "bool", "date", "timestamp", "double", "string"]);
        assert_eq!(back.table.row_text(0), "id,code,x,ok,when,at,big,id_2");
        // Nothing in it, and names alone.
        assert_eq!(again(write(&Table::new("", ','), true, None).unwrap().0).table.rows(), 0);
        assert_eq!(again(write(&Table::new("a,b\n", ','), true, None).unwrap().0).table.text(), "a,b\n");
        // One column, whose empty cell is a missing value.
        let one = again(write(&Table::new("a\nx\n\"\"\ny\n", ','), true, None).unwrap().0);
        assert_eq!(one.table.rows(), 4);
        assert_eq!(all(write(&one.table, true, Some(&one.shape)).unwrap().0)[0].column(0).null_count(), 1);
    }

    /// More rows than are read are never written over.
    #[test]
    fn a_part_of_a_file_is_not_the_file() {
        let path = samples().join("every-type-snappy.parquet");
        let part = read(&path, 50).unwrap();
        assert_eq!((part.table.rows(), part.shape.total, part.shape.whole), (51, 1_200, false));
    }

    /// `FILE_CORE_PARQUET=<in>:<out>` writes a file out again, to be read by
    /// another program, and says how long each way took.
    #[test]
    fn a_file_to_look_at() {
        let Ok(paths) = std::env::var("FILE_CORE_PARQUET") else { return };
        let (from, to) = paths.split_once(':').unwrap();
        let at = std::time::Instant::now();
        let read = read(Path::new(from), usize::MAX).unwrap();
        let took = at.elapsed();
        let at = std::time::Instant::now();
        let (out, wide) = write(&read.table, true, Some(&read.shape)).unwrap();
        eprintln!("{} rows, read {took:?}, written {:?}, whole {}, {wide:?}", read.table.rows(), at.elapsed(), read.shape.whole);
        std::fs::write(to, out).unwrap();
    }
}
