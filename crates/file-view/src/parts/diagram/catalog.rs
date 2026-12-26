//! The diagrams there are, by the groups Office's gallery has them in: the
//! id a file knows each by, its name in Office, and which sum of `lay.rs`
//! sets it out.

use crate::i18n::phrase;

/// Office's groups, in its order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    List,
    Process,
    Cycle,
    Hierarchy,
    Relationship,
    Matrix,
    Pyramid,
    Picture,
}

impl Group {
    pub const ALL: [Group; 8] = [Group::List, Group::Process, Group::Cycle, Group::Hierarchy, Group::Relationship, Group::Matrix, Group::Pyramid, Group::Picture];

    pub fn words(self) -> &'static str {
        match self {
            Group::List => phrase("List"),
            Group::Process => phrase("Process"),
            Group::Cycle => phrase("Cycle"),
            Group::Hierarchy => phrase("Hierarchy"),
            Group::Relationship => phrase("Relationship"),
            Group::Matrix => phrase("Matrix"),
            Group::Pyramid => phrase("Pyramid"),
            Group::Picture => phrase("Picture"),
        }
    }

    /// How a file has it.
    pub(super) fn id(self) -> &'static str {
        match self {
            Group::List => "list",
            Group::Process => "process",
            Group::Cycle => "cycle",
            Group::Hierarchy => "hierarchy",
            Group::Relationship => "relationship",
            Group::Matrix => "matrix",
            Group::Pyramid => "pyramid",
            Group::Picture => "picture",
        }
    }
}

/// Which sum sets a layout out.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum How {
    Blocks,
    Bullets,
    Columns,
    Boxes,
    Blocklist,
    ChevronsDown,
    ArrowList,
    Grouped,
    Stacked,
    Table,
    Trapezoids,
    Squares,
    Curve,
    Lined,
    Steps,
    Accents,
    Flow,
    OnArrow,
    Arrows,
    Timeline,
    Chevrons,
    Closed,
    ChevronRows,
    StepsDown,
    Staggered,
    Segments,
    BendsBack,
    Bends,
    StepsUp,
    StepsBent,
    Swoosh,
    Funnel,
    Gears,
    Sum,
    Cycle,
    TextCycle,
    BlockCycle,
    PlainCycle,
    Continuous,
    AllWays,
    Slices,
    Pie,
    CycleMatrix,
    RadialCycle,
    Radial,
    RadialOut,
    RadialIn,
    RadialVenn,
    Org,
    Tree,
    TreeAcross,
    OrgAcross,
    TreeTall,
    TreeList,
    TableTree,
    Venn,
    VennRow,
    VennStack,
    Target,
    Nested,
    TargetList,
    Balance,
    Ideas,
    PlusMinus,
    Apart,
    Together,
    Counter,
    Against,
    Ribbon,
    Matrix,
    TitledMatrix,
    GridMatrix,
    Pyramid,
    PyramidDown,
    PyramidList,
    PyramidParts,
    Captions,
    PictureGrid,
    Captioned,
    PictureBlocks,
    PictureColumns,
    PictureBand,
    PictureRows,
    PictureAccents,
    PictureStrips,
    PictureNotes,
    PictureBends,
    PictureSteps,
}

/// How a layout is told to Office in its definition: the algorithm nearest to its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Way {
    Across,
    Down,
    Snake,
    Round,
    Spokes,
    Tree,
    TreeAcross,
    Pyramid,
}

pub struct Layout {
    /// The end of its address in a file, `2005/8/layout/process1`.
    pub id: &'static str,
    pub name: &'static str,
    /// The groups it is shown in, its own first.
    pub groups: &'static [Group],
    pub(super) how: How,
    /// How many things a new one has, and how many are under each, by how deep.
    pub(super) begins: (usize, &'static [usize]),
    /// What Office calls the drawing it stands in, and the place of a picture.
    pub(super) root: &'static str,
    pub(super) image: &'static str,
    pub(super) way: Way,
}

impl Layout {
    /// Whether its things have pictures.
    pub fn pictures(&self) -> bool {
        !self.image.is_empty()
    }

    /// Whether what is under a thing's own is in shapes of its own.
    pub fn tree(&self) -> bool {
        matches!(self.way, Way::Tree | Way::TreeAcross)
    }

    /// The whole address of it.
    pub fn address(&self) -> String {
        format!("urn:microsoft.com/office/officeart/{}", self.id)
    }

    /// The layout a file names, by its address or by the end of it.
    pub fn of(address: &str) -> Option<&'static Layout> {
        let end = |id: &str| id.rsplit('/').next().and_then(|a| a.split('#').next()).unwrap_or("").trim().to_ascii_lowercase();
        let want = end(address);
        LAYOUTS.iter().find(|l| end(l.id) == want)
    }
}

#[allow(clippy::too_many_arguments)]
const fn one(id: &'static str, name: &'static str, how: How, groups: &'static [Group], begins: (usize, &'static [usize]), root: &'static str, image: &'static str, way: Way) -> Layout {
    Layout { id, name, groups, how, begins, root, image, way }
}

pub static LAYOUTS: &[Layout] = &[
    one("2005/8/layout/default", phrase("Basic Block List"), How::Blocks, &[Group::List], (5, &[]), "diagram", "", Way::Snake),
    one("2005/8/layout/vList2", phrase("Vertical Bullet List"), How::Bullets, &[Group::List], (2, &[1]), "linear", "", Way::Down),
    one("2005/8/layout/hList1", phrase("Horizontal Bullet List"), How::Columns, &[Group::List], (3, &[2]), "Name0", "", Way::Across),
    one("2005/8/layout/list1", phrase("Vertical Box List"), How::Boxes, &[Group::List], (3, &[1]), "linear", "", Way::Down),
    one("2005/8/layout/vList5", phrase("Vertical Block List"), How::Blocklist, &[Group::List], (3, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/chevron2", phrase("Vertical Chevron List"), How::ChevronsDown, &[Group::List, Group::Process], (3, &[2]), "linearFlow", "", Way::Down),
    one("2005/8/layout/vList6", phrase("Vertical Arrow List"), How::ArrowList, &[Group::List, Group::Process], (2, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/lProcess2", phrase("Grouped List"), How::Grouped, &[Group::List, Group::Relationship], (3, &[2]), "theList", "", Way::Across),
    one("2005/8/layout/hList9", phrase("Stacked List"), How::Stacked, &[Group::List], (2, &[2]), "list", "", Way::Across),
    one("2005/8/layout/hList3", phrase("Table List"), How::Table, &[Group::List], (1, &[3]), "composite", "", Way::Across),
    one("2005/8/layout/hList6", phrase("Trapezoid List"), How::Trapezoids, &[Group::List], (3, &[2]), "Name0", "", Way::Across),
    one("2008/layout/SquareAccentList", phrase("Square Accent List"), How::Squares, &[Group::List], (2, &[3]), "layout", "", Way::Across),
    one("2008/layout/VerticalCurvedList", phrase("Vertical Curved List"), How::Curve, &[Group::List], (3, &[]), "Name0", "", Way::Down),
    one("2008/layout/LinedList", phrase("Lined List"), How::Lined, &[Group::List, Group::Hierarchy], (1, &[3]), "vert0", "", Way::Down),
    one("2005/8/layout/process1", phrase("Basic Process"), How::Steps, &[Group::Process], (3, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/process3", phrase("Accent Process"), How::Accents, &[Group::Process], (3, &[1]), "linearFlow", "", Way::Across),
    one("2005/8/layout/hProcess4", phrase("Alternating Flow"), How::Flow, &[Group::Process], (3, &[2]), "Name0", "", Way::Across),
    one("2005/8/layout/hProcess9", phrase("Continuous Block Process"), How::OnArrow, &[Group::Process], (3, &[]), "CompostProcess", "", Way::Across),
    one("2005/8/layout/hProcess6", phrase("Process Arrows"), How::Arrows, &[Group::Process], (3, &[2]), "theList", "", Way::Across),
    one("2005/8/layout/hProcess11", phrase("Basic Timeline"), How::Timeline, &[Group::Process], (3, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/chevron1", phrase("Basic Chevron Process"), How::Chevrons, &[Group::Process], (3, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/hChevron3", phrase("Closed Chevron Process"), How::Closed, &[Group::Process], (3, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/lProcess3", phrase("Chevron List"), How::ChevronRows, &[Group::Process], (3, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/process2", phrase("Vertical Process"), How::StepsDown, &[Group::Process], (3, &[]), "linearFlow", "", Way::Down),
    one("2005/8/layout/vProcess5", phrase("Staggered Process"), How::Staggered, &[Group::Process], (3, &[]), "outerComposite", "", Way::Down),
    one("2005/8/layout/process4", phrase("Segmented Process"), How::Segments, &[Group::Process, Group::List], (3, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/process5", phrase("Basic Bending Process"), How::BendsBack, &[Group::Process], (5, &[]), "diagram", "", Way::Snake),
    one("2005/8/layout/bProcess3", phrase("Repeating Bending Process"), How::Bends, &[Group::Process], (5, &[]), "Name0", "", Way::Snake),
    one("2009/3/layout/StepUpProcess", phrase("Step Up Process"), How::StepsUp, &[Group::Process], (3, &[]), "rootnode", "", Way::Across),
    one("2005/8/layout/StepDownProcess", phrase("Step Down Process"), How::StepsBent, &[Group::Process], (3, &[1]), "rootnode", "", Way::Down),
    one("2005/8/layout/arrow2", phrase("Upward Arrow"), How::Swoosh, &[Group::Process], (3, &[]), "arrowDiagram", "", Way::Across),
    one("2005/8/layout/funnel1", phrase("Funnel"), How::Funnel, &[Group::Relationship, Group::Process], (4, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/gear1", phrase("Gear"), How::Gears, &[Group::Relationship, Group::Process, Group::Cycle], (3, &[]), "composite", "", Way::Across),
    one("2005/8/layout/equation1", phrase("Equation"), How::Sum, &[Group::Relationship, Group::Process], (3, &[]), "linearFlow", "", Way::Across),
    one("2005/8/layout/cycle2", phrase("Basic Cycle"), How::Cycle, &[Group::Cycle], (5, &[]), "cycle", "", Way::Round),
    one("2005/8/layout/cycle1", phrase("Text Cycle"), How::TextCycle, &[Group::Cycle], (5, &[]), "cycle", "", Way::Round),
    one("2005/8/layout/cycle5", phrase("Block Cycle"), How::BlockCycle, &[Group::Cycle], (5, &[]), "cycle", "", Way::Round),
    one("2005/8/layout/cycle6", phrase("Nondirectional Cycle"), How::PlainCycle, &[Group::Cycle, Group::Relationship], (5, &[]), "cycle", "", Way::Round),
    one("2005/8/layout/cycle3", phrase("Continuous Cycle"), How::Continuous, &[Group::Cycle], (5, &[]), "Name0", "", Way::Round),
    one("2005/8/layout/cycle7", phrase("Multidirectional Cycle"), How::AllWays, &[Group::Cycle], (3, &[]), "Name0", "", Way::Round),
    one("2005/8/layout/cycle8", phrase("Segmented Cycle"), How::Slices, &[Group::Cycle], (3, &[]), "compositeShape", "", Way::Round),
    one("2005/8/layout/chart3", phrase("Basic Pie"), How::Pie, &[Group::Cycle, Group::Relationship], (3, &[]), "compositeShape", "", Way::Round),
    one("2005/8/layout/cycle4", phrase("Cycle Matrix"), How::CycleMatrix, &[Group::Matrix, Group::Cycle, Group::Relationship], (4, &[1]), "cycleMatrixDiagram", "", Way::Round),
    one("2005/8/layout/radial6", phrase("Radial Cycle"), How::RadialCycle, &[Group::Cycle, Group::Relationship], (1, &[4]), "Name0", "", Way::Spokes),
    one("2005/8/layout/radial1", phrase("Basic Radial"), How::Radial, &[Group::Relationship, Group::Cycle], (1, &[4]), "cycle", "", Way::Spokes),
    one("2005/8/layout/radial5", phrase("Diverging Radial"), How::RadialOut, &[Group::Relationship, Group::Cycle], (1, &[4]), "Name0", "", Way::Spokes),
    one("2005/8/layout/radial4", phrase("Converging Radial"), How::RadialIn, &[Group::Relationship], (1, &[3]), "cycle", "", Way::Spokes),
    one("2005/8/layout/radial3", phrase("Radial Venn"), How::RadialVenn, &[Group::Relationship, Group::Cycle], (1, &[4]), "composite", "", Way::Spokes),
    one("2005/8/layout/orgChart1", phrase("Organization Chart"), How::Org, &[Group::Hierarchy], (1, &[3]), "hierChild1", "", Way::Tree),
    one("2005/8/layout/hierarchy1", phrase("Hierarchy"), How::Tree, &[Group::Hierarchy], (1, &[2, 2]), "hierChild1", "", Way::Tree),
    one("2005/8/layout/hierarchy2", phrase("Horizontal Hierarchy"), How::TreeAcross, &[Group::Hierarchy], (1, &[2, 2]), "diagram", "", Way::TreeAcross),
    one("2009/3/layout/HorizontalOrganizationChart", phrase("Horizontal Organization Chart"), How::OrgAcross, &[Group::Hierarchy], (1, &[3]), "hierChild1", "", Way::TreeAcross),
    one("2008/layout/HorizontalMultiLevelHierarchy", phrase("Horizontal Multi-Level Hierarchy"), How::TreeTall, &[Group::Hierarchy], (1, &[3]), "Name0", "", Way::TreeAcross),
    one("2005/8/layout/hierarchy3", phrase("Hierarchy List"), How::TreeList, &[Group::Hierarchy, Group::List, Group::Relationship], (2, &[2]), "diagram", "", Way::Tree),
    one("2005/8/layout/hierarchy4", phrase("Table Hierarchy"), How::TableTree, &[Group::Hierarchy, Group::List, Group::Relationship], (1, &[2, 2]), "Name0", "", Way::Tree),
    one("2005/8/layout/venn1", phrase("Basic Venn"), How::Venn, &[Group::Relationship], (3, &[]), "compositeShape", "", Way::Round),
    one("2005/8/layout/venn3", phrase("Linear Venn"), How::VennRow, &[Group::Relationship], (4, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/venn2", phrase("Stacked Venn"), How::VennStack, &[Group::Relationship], (4, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/target1", phrase("Basic Target"), How::Target, &[Group::Relationship], (3, &[]), "composite", "", Way::Across),
    one("2005/8/layout/target2", phrase("Nested Target"), How::Nested, &[Group::Relationship], (3, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/target3", phrase("Target List"), How::TargetList, &[Group::Relationship, Group::List], (3, &[2]), "Name0", "", Way::Down),
    one("2005/8/layout/balance1", phrase("Balance"), How::Balance, &[Group::Relationship], (2, &[2]), "outerComposite", "", Way::Across),
    one("2009/3/layout/OpposingIdeas", phrase("Opposing Ideas"), How::Ideas, &[Group::Relationship], (2, &[2]), "Name0", "", Way::Across),
    one("2009/3/layout/PlusandMinus", phrase("Plus and Minus"), How::PlusMinus, &[Group::Relationship], (2, &[]), "Name0", "", Way::Across),
    one("2005/8/layout/arrow1", phrase("Diverging Arrows"), How::Apart, &[Group::Relationship, Group::Process], (2, &[]), "cycle", "", Way::Across),
    one("2005/8/layout/arrow5", phrase("Converging Arrows"), How::Together, &[Group::Relationship, Group::Process], (2, &[]), "diagram", "", Way::Across),
    one("2005/8/layout/arrow3", phrase("Counterbalance Arrows"), How::Counter, &[Group::Relationship], (2, &[]), "compositeShape", "", Way::Down),
    one("2005/8/layout/arrow4", phrase("Opposing Arrows"), How::Against, &[Group::Relationship, Group::Process], (2, &[]), "compositeShape", "", Way::Down),
    one("2005/8/layout/arrow6", phrase("Arrow Ribbon"), How::Ribbon, &[Group::Relationship, Group::Process], (2, &[]), "compositeShape", "", Way::Across),
    one("2005/8/layout/matrix3", phrase("Basic Matrix"), How::Matrix, &[Group::Matrix], (4, &[]), "matrix", "", Way::Snake),
    one("2005/8/layout/matrix1", phrase("Titled Matrix"), How::TitledMatrix, &[Group::Matrix], (1, &[4]), "diagram", "", Way::Snake),
    one("2005/8/layout/matrix2", phrase("Grid Matrix"), How::GridMatrix, &[Group::Matrix], (4, &[]), "matrix", "", Way::Snake),
    one("2005/8/layout/pyramid1", phrase("Basic Pyramid"), How::Pyramid, &[Group::Pyramid], (3, &[]), "Name0", "", Way::Pyramid),
    one("2005/8/layout/pyramid3", phrase("Inverted Pyramid"), How::PyramidDown, &[Group::Pyramid], (3, &[]), "Name0", "", Way::Pyramid),
    one("2005/8/layout/pyramid2", phrase("Pyramid List"), How::PyramidList, &[Group::Pyramid, Group::List], (3, &[]), "compositeShape", "", Way::Down),
    one("2005/8/layout/pyramid4", phrase("Segmented Pyramid"), How::PyramidParts, &[Group::Pyramid, Group::Relationship], (4, &[]), "compositeShape", "", Way::Pyramid),
    one("2005/8/layout/pList1", phrase("Picture Caption List"), How::Captions, &[Group::Picture, Group::List], (4, &[]), "Name0", "pictRect", Way::Snake),
    one("2008/layout/PictureGrid", phrase("Picture Grid"), How::PictureGrid, &[Group::Picture], (4, &[]), "Name0", "rect1", Way::Snake),
    one("2008/layout/CaptionedPictures", phrase("Captioned Pictures"), How::Captioned, &[Group::Picture], (3, &[]), "Name0", "Image", Way::Snake),
    one("2008/layout/BendingPictureBlocks", phrase("Bending Picture Blocks"), How::PictureBlocks, &[Group::Picture], (3, &[]), "Name0", "rect1", Way::Snake),
    one("2005/8/layout/pList2", phrase("Horizontal Picture List"), How::PictureColumns, &[Group::Picture, Group::List], (3, &[]), "Name0", "imagNode", Way::Across),
    one("2005/8/layout/hList7", phrase("Continuous Picture List"), How::PictureBand, &[Group::Picture, Group::List, Group::Process, Group::Relationship], (3, &[]), "Name0", "imagNode", Way::Across),
    one("2005/8/layout/vList4", phrase("Vertical Picture List"), How::PictureRows, &[Group::Picture, Group::List], (3, &[1]), "linear", "img", Way::Down),
    one("2005/8/layout/vList3", phrase("Vertical Picture Accent List"), How::PictureAccents, &[Group::Picture, Group::List], (3, &[]), "linearFlow", "imgShp", Way::Down),
    one("2008/layout/PictureStrips", phrase("Picture Strips"), How::PictureStrips, &[Group::Picture, Group::List], (3, &[]), "Name0", "rect2", Way::Down),
    one("2005/8/layout/hList2", phrase("Picture Accent List"), How::PictureNotes, &[Group::Picture, Group::List, Group::Relationship], (2, &[2]), "linearFlow", "image", Way::Across),
    one("2005/8/layout/bList2", phrase("Bending Picture Accent List"), How::PictureBends, &[Group::Picture, Group::List], (3, &[1]), "diagram", "adorn", Way::Snake),
    one("2005/8/layout/hProcess10", phrase("Picture Accent Process"), How::PictureSteps, &[Group::Picture, Group::Process], (3, &[]), "Name0", "imagSh", Way::Across),
];
