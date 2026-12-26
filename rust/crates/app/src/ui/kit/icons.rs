//! The icons of the main window, by what they stand for. They are Lucide icons (ISC licence)
//! from gpui-kit. Add a line here to use another one: the line embeds it in the app.
//!
//! `kit::icon(icons::BOARD, 20.)`
use gpui_kit::assets::IconName;
use gpui_kit::*;

macro_rules! icons {
    ($($role:ident = $name:ident;)*) => {
        gpui_kit::assets::icon_assets!(Chosen, [$($name),*]);
        $(pub const $role: IconName = IconName::$name;)*
        /// Every role with its icon, for the gallery and the test.
        pub(super) const ALL: &[(&str, IconName)] = &[$((stringify!($role), IconName::$name)),*];
    };
}

icons! {
    // Places
    MEETING = MessageSquareText;
    TRANSCRIPT = Captions;
    SAVED = Bookmark;
    CONTEXT = Library;
    MODES = SlidersHorizontal;
    BOARD = SquareKanban;
    PULL_REQUEST = GitPullRequest;
    PROJECTS = FolderGit2;
    CODE = SquareTerminal;
    MEMBERS = Users;
    SETTINGS = Settings;
    GITHUB = Github;
    AGENT = Bot;
    AUDIO = AudioLines;
    KEYBOARD = Keyboard;
    MOVE = Move;
    STEALTH = EyeOff;
    DESKTOP = Monitor;
    APPEARANCE = Palette;
    // Things to do
    ADD = Plus;
    CLOSE = X;
    SEARCH = Search;
    EDIT = Pencil;
    COPY = Copy;
    DELETE = Trash;
    REFRESH = RefreshCw;
    OPEN = ExternalLink;
    SEND = SendHorizontal;
    STOP = Square;
    PLAY = Play;
    PAUSE = Pause;
    END = PhoneOff;
    RECORD = Disc;
    LISTEN = Headphones;
    LISTEN_OFF = HeadphoneOff;
    MIC = Mic;
    MIC_OFF = MicOff;
    ROOM = Volume2;
    INVITE = UserPlus;
    FOCUS = Focus;
    WIDGET = PictureInPicture2;
    SCREENSHOT = Crop;
    SCREEN = MonitorUp;
    IMPROVE = WandSparkles;
    NEW_CHAT = MessageSquarePlus;
    RESET = RotateCcw;
    ATTACH = Paperclip;
    EXPORT = Download;
    PUBLISH = Upload;
    FILTER = ListFilter;
    MORE = Ellipsis;
    BACK = ArrowLeft;
    FORWARD = ArrowRight;
    // States
    CHECK = Check;
    UP = ChevronUp;
    DOWN = ChevronDown;
    RIGHT = ChevronRight;
    INFO = Info;
    WARNING = TriangleAlert;
    ERROR = CircleAlert;
    DONE = CircleCheck;
    BUSY = LoaderCircle;
    LOCK = Lock;
    CLOCK = Clock;
    FILE = FileText;
    PERSON = User;
    CHOSEN = CircleDot;
    NOT_CHOSEN = Circle;
    // Kinds of files
    FILE_WORD = FileType;
    FILE_SLIDES = Presentation;
    FILE_TABLE = FileSpreadsheet;
    FILE_DATA = Braces;
    FILE_CODE = FileCode;
    FILE_NOTES = NotebookText;
    // The modes that come with the app, and one's own
    MODE_GENERAL = Sparkles;
    MODE_INTERVIEW = BriefcaseBusiness;
    MODE_BEHAVIORAL = MessageCircleHeart;
    MODE_CODING = CodeXml;
    MODE_DESIGN = Network;
    MODE_CASE = ChartPie;
    MODE_SCREEN = PhoneCall;
    MODE_SALES = BadgeDollarSign;
    MODE_RECRUITING = UserRoundSearch;
    MODE_TEAM = Users;
    MODE_LECTURE = GraduationCap;
    MODE_OWN = NotebookPen;
    // The window itself
    PREVIOUS = ChevronLeft;
    COLLAPSE = Minus;
    SUBMIT = ArrowUp;
    SIDE = PanelLeft;
    EXPAND = Maximize;
    SHRINK = Minimize;
    COLUMNS = Columns2;
    ROWS = Rows2;
    WINDOW_MIN = WindowMinimize;
    WINDOW_MAX = WindowMaximize;
    WINDOW_RESTORE = WindowRestore;
    WINDOW_CLOSE = WindowClose;
}

/// The icons above, then the ones gpui-component draws inside its own controls.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match Chosen.load(path)? {
            Some(found) => Ok(Some(found)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = Chosen.list(path)?;
        all.extend(gpui_kit::assets::Assets.list(path)?);
        all.sort();
        all.dedup();
        Ok(all)
    }
}

/// An icon, square, in the colour of the text around it unless it gets its own:
/// `kit::icon(icons::CHECK, 16.).text_color(t::green_text())`
pub fn icon(name: IconName, size: f32) -> gpui_kit::component::Icon {
    gpui_kit::component::Icon::new(name).size(px(size))
}

/// Provider artwork keeps its own colours. Ordinary icons inherit the surrounding text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Icon(IconName),
    Codex,
}

impl From<IconName> for Mark {
    fn from(name: IconName) -> Self { Self::Icon(name) }
}

impl Mark {
    pub fn element(self, size: f32) -> AnyElement {
        self.with_ink(size, crate::theme::text())
    }

    pub fn with_ink(self, size: f32, ink: Rgba) -> AnyElement {
        match self {
            Self::Icon(name) => icon(name, size).flex_none().into_any_element(),
            Self::Codex => img(crate::assets::codex_mark(Hsla::from(ink).l < 0.5)).size(px(size)).flex_none().into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn every_icon_is_embedded() {
        for (role, name) in ALL {
            let path = name.clone().path();
            assert!(AppAssets.load(&path).ok().flatten().is_some_and(|svg| !svg.is_empty()), "{role}: {path}");
        }
        // And the ones the overlay and the library draw are still there.
        for path in ["icons/chevron-down.svg", "icons/circle-x.svg"] {
            assert!(AppAssets.load(path).ok().flatten().is_some(), "{path}");
        }
    }
}
