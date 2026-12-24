//! What Excel 16.118 shows, read off its cells. (Studio addition.)

use crate::{NumberFormat, format_value, tidy};
use gridcraft_core::{DateSystem, Value};

fn show(code: &str, n: f64) -> String {
    format_value(&Value::Number(n), &NumberFormat::parse(code), DateSystem::default()).text
}

#[test]
fn a_number_reads_as_excel_has_it() {
    for (code, n, says) in [
        ("General", 0.00001234, "0.00001234"),
        ("General", 1e-9, "0.000000001"),
        ("General", 1e-10, "1E-10"),
        ("General", -0.5722990447, "-0.572299045"),
        ("0", -0.256, "0"),
        ("0.0,", -1.0, "0.0"),
        ("0;-0", -0.256, "-0"),
        ("0.00", -0.256, "-0.26"),
        ("# ??/??", -0.256, "- 11/43"),
        ("##0.0E+0", 0.0, "000.0E+0"),
        ("0.00E+00", 0.0, "0.00E+00"),
    ] {
        assert_eq!(show(code, n), says, "{n} as {code}");
    }
    let said = |code: &str| format_value(&Value::Bool(true), &NumberFormat::parse(code), DateSystem::default()).text;
    assert_eq!((said("0;0;0;\"said \"@").as_str(), said(";;;").as_str(), said("0").as_str()), ("said TRUE", "", "TRUE"));
}

#[test]
fn a_date_reads_in_the_language_it_names() {
    for (code, n, says) in [
        ("[$-804]yyyy\"年\"m\"月\"d\"日\" dddd", 45292.75, "2024年1月1日 星期一"),
        ("[$-804]aaa mmm mmmm mmmmm", 32875.3, "周二 1月 一月 一"),
        ("aaaa", 45292.75, "星期一"),
        ("[$-804]AM/PM h:mm", 45292.75, "下午 6:00"),
        ("[$-404]ddd mmmm", 9862.0, "週五 12月"),
        ("[$-411]ggge\"年\"m\"月\"d\"日\"", 45292.75, "令和6年1月1日"),
        ("[$-411]g ee", 9862.0, "S 01"),
        ("[$-411]aaaa AM/PM", 16000.0, "木曜日 午前"),
        ("ggge", 45292.75, "2024"),
        ("[$-412]ddd dddd mmm", 45292.75, "월 월요일 1월"),
        ("[$-40C]ddd dddd mmm mmmm", 45323.0, "jeu. jeudi févr. février"),
        ("[$-407]ddd dddd mmm mmmm", 45352.0, "Fr Freitag Mär März"),
        ("[$-C0A]ddd dddd mmm mmmm", 45413.0, "mi. miércoles may. mayo"),
        ("[DBNum1][$-804]yyyy\"年\"m\"月\"d\"日\"", 9862.0, "一九二六年十二月三十一日"),
        ("[DBNum1][$-804]h\"时\"mm\"分\"", 0.3819, "九时○九分"),
    ] {
        assert_eq!(show(code, n), says, "{n} as {code}");
    }
}

#[test]
fn a_number_is_said_in_words() {
    for (code, n, says) in [
        ("[DBNum1][$-804]General", 1010.0, "一千○一十"),
        ("[DBNum1][$-804]General", 10500.0, "一万○五百"),
        ("[DBNum1][$-804]General", 1001000.0, "一百万一千"),
        ("[DBNum1][$-804]General", 123456789.0, "一亿二千三百四十五万六千七百八十九"),
        ("[DBNum2][$-804]General\"元整\"", 1234.5678, "壹仟贰佰叁拾肆.伍陆柒捌元整"),
        ("[DBNum2][$-804]0.00", 105.0, "壹零伍.零零"),
        ("[DBNum2][$-804]#,##0", 1010.0, "壹,零壹零"),
        ("[DBNum3][$-804]0", 45600.9, "４５６０１"),
        ("[DBNum1][$-411]General", 1010.0, "千十"),
        ("[DBNum2][$-411]General", 10500.0, "壱萬伍百"),
        ("[DBNum3][$-411]General", 123456789.0, "１億２千３百４十５万６千７百８十９"),
    ] {
        assert_eq!(show(code, n), says, "{n} as {code}");
    }
}

#[test]
fn a_code_excel_would_refuse_is_put_right() {
    for (code, is) in [
        ("0 kg", "0 \"kg\""),
        ("0b", "0\"b\""),
        ("0 days", "0 \"days\""),
        ("#,##0.00;[Red](#,##0.00)", "#,##0.00;[Red](#,##0.00)"),
        ("0.00E+00", "0.00E+00"),
        ("yyyy-mm-dd hh:mm:ss.000", "yyyy-mm-dd hh:mm:ss.000"),
        ("d mmm\" in \"yyyy", "d mmm\" in \"yyyy"),
        ("[$-411]ggge\"年\"", "[$-411]ggge\"年\""),
        ("General kg", "General \"kg\""),
        ("[h]:mm AM/PM", "[h]:mm AM/PM"),
        ("_(* #,##0_);_(* \"-\"_);_(@_)", "_(* #,##0_);_(* \"-\"_);_(@_)"),
        ("[$-804]aaaa", "[$-804]aaaa"),
        ("\\x0\"g\"", "\\x0\"g\""),
    ] {
        assert_eq!(tidy(code), is, "{code}");
    }
}
