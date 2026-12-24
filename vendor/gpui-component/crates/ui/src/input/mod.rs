mod clear_button;
mod content_type;
mod input;
mod number_input;
mod otp_input;
mod overlay;
pub(crate) mod popovers;
mod search;
pub use search::{FindState, FindTarget, SearchPanel};
pub(crate) use search::init as search_init;

pub(crate) use clear_button::*;
pub use content_type::*;
#[cfg(not(feature = "tree-sitter"))]
pub struct Tree;
/// The shared editing engine. Internal to the framework: components reach it
/// through the concrete state of their control, never across the public API.
pub(crate) use gpui_base::input::InputBaseState;
pub use gpui_base::input::{
    AutoPairs, Backspace, BufferPoint, CodeActionItem, CodeActionProvider, CompletionMenuOptions,
    CompletionProvider, Copy, Cut, DefinitionProvider, Delete, DeleteToBeginningOfLine,
    DeleteToEndOfLine, DeleteToNextWordEnd, DeleteToPreviousWordStart, DisplayMap, DisplayPoint,
    DocumentColorProvider, DocumentRangeSemanticTokensProvider, EditorState, Enter, Escape,
    FoldRange, GoToDefinition, GutterMark, HighlightStyleResolver, HoverPopoverState, HoverProvider, Indent,
    IndentInline, InputEdit, InputEvent, InputHighlighter, InputHighlighterFactory, InputState,
    Lsp, MaskPattern, NewLine, NextLine, MoveDown, MoveEnd, MoveHome, MoveLeft, MovePageDown, MovePageUp, MoveRight,
    MoveToEnd, MoveToEndOfLine, MoveToNextWord, MoveToPreviousWord, MoveToStart, MoveToStartOfLine,
    MoveUp, Outdent, OutdentInline, Paste, Point, Redo, Replace, Rope, RopeExt, RopeLines, Search,
    SelectAll, SelectToEnd, SelectToEndOfLine, SelectToNextWordEnd, SelectToPreviousWordStart,
    SelectToStart, SelectToStartOfLine, Selection, ShowCharacterPalette, ShowDocumentHandler,
    TabSize, TextDecoration, TextDecorationCollection, TextareaState, ToggleCodeActions, Undo,
    WrappingIndent,
};
pub use gpui_base::input::{EditorMode, InputMode, InputModeKind, SearchOptions, TextareaMode};
#[doc(hidden)]
mod editor;
mod state;
mod textarea;
pub use editor::Editor;

/// The menu every field shows at a right click that has none of its own
/// (`Input::on_secondary_click`): the application's to draw, given what
/// can be done in the field, its focus, and where the click was. Without
/// one a right click shows nothing: the system's menus are not used.
/// (Studio addition.)
#[derive(Clone)]
#[allow(clippy::type_complexity)]
pub struct FieldMenu(
    pub  std::rc::Rc<
        dyn Fn(
            gpui_base::input::InputContextMenuCapabilities,
            gpui::FocusHandle,
            gpui::Point<gpui::Pixels>,
            &mut gpui::Window,
            &mut gpui::App,
        ),
    >,
);

impl gpui::Global for FieldMenu {}
pub use input::*;
pub use lsp_types::Position;
pub use number_input::{NumberInput, NumberInputEvent, NumberStep, StepAction};
pub use otp_input::*;
pub use state::AnyInputState;
pub use textarea::Textarea;
