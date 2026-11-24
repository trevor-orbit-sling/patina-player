//! The v1 wire types. Optional settings leave an individual choice at the desktop default.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! choices {
    ($name:ident { $($variant:ident),+ $(,)? }) => {
        #[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($variant),+ }
    };
}
macro_rules! section {
    ($(#[$attr:meta])* $name:ident { $($(#[$field_attr:meta])* $field:ident: $ty:ty),* $(,)? }) => {
        $(#[$attr])*
        #[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
        #[serde(default, rename_all = "camelCase")]
        pub struct $name { $($(#[$field_attr])* #[serde(skip_serializing_if = "Option::is_none")] pub $field: Option<$ty>),* }
    };
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    #[schemars(range(min = 1, max = 1))]
    pub format_version: u8,
    pub metadata: Metadata,
    #[serde(flatten)]
    pub sections: Sections,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Metadata {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Sections {
    Colors {
        theme: Theme,
    },
    NowPlaying {
        now_playing: NowPlaying,
    },
    App {
        theme: Theme,
        now_playing: NowPlaying,
        lists: Lists,
    },
}

choices!(Mode {
    SystemLightDark,
    Light,
    Dark,
    Black,
    SystemLightBlack
});
choices!(Source {
    System,
    Custom,
    Theme,
    Omarchy
});
choices!(Palette {
    TonalSpot,
    Neutral,
    Vibrant,
    Expressive,
    Rainbow,
    FruitSalad,
    Monochrome,
    Fidelity,
    Content
});
choices!(Contrast {
    VeryLow,
    Low,
    Default,
    High,
    VeryHigh
});
choices!(PlayingSource {
    Disabled,
    Material,
    ThemeMode,
    Dominant,
    Vibrant
});
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Spec {
    #[serde(rename = "2021")]
    V2021,
    #[serde(rename = "2025")]
    V2025,
}

/// RGB or Android-order ARGB. Retains the exact spelling of imported colour values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Color(#[schemars(regex(pattern = r"^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"))] pub String);

section!(Theme {
    mode: Mode,
    source: Source,
    seed: Color,
    palette: Palette,
    spec: Spec,
    contrast: Contrast,
    now_playing: PlayingSource,
    ignore_surfaces: bool,
    instant: bool,
    #[schemars(range(min = 0, max = 2))]
    radius: f64,
    /// Local system font family or one of the shell presets (system, noto, mono).
    font: String,
    schemes: Box<Schemes>,
});
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Schemes {
    pub light: Roles,
    pub dark: Roles,
}

macro_rules! roles {
    ($($role:ident),+ ; $($dim:ident),+) => {
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all="camelCase")]
        pub struct Roles {
            $(pub $role: Color,)+
            $(#[serde(default, skip_serializing_if="Option::is_none")] pub $dim: Option<Color>,)+
        }
        impl Roles {
            /// Tokens in pp-theme fixed_scheme input order (#AARRGGBB for eight digits).
            pub fn tokens(&self) -> pp_theme::Tokens {
                let mut out = BTreeMap::new();
                $(out.insert(token_name(stringify!($role)), self.$role.0.clone());)+
                $(if let Some(color) = &self.$dim {
                    out.insert(token_name(stringify!($dim)), color.0.clone());
                })+
                out
            }
        }
    };
}
fn token_name(name: &str) -> String {
    format!("--md-sys-color-{}", name.replace('_', "-"))
}
roles!(
    primary, on_primary, primary_container, on_primary_container, inverse_primary,
    secondary, on_secondary, secondary_container, on_secondary_container,
    tertiary, on_tertiary, tertiary_container, on_tertiary_container,
    error, on_error, error_container, on_error_container, background, on_background,
    surface, on_surface, surface_variant, on_surface_variant, surface_tint,
    inverse_surface, inverse_on_surface, outline, outline_variant, shadow, scrim,
    primary_fixed, primary_fixed_dim, on_primary_fixed, on_primary_fixed_variant,
    secondary_fixed, secondary_fixed_dim, on_secondary_fixed, on_secondary_fixed_variant,
    tertiary_fixed, tertiary_fixed_dim, on_tertiary_fixed, on_tertiary_fixed_variant,
    surface_dim, surface_bright, surface_container_lowest, surface_container_low,
    surface_container, surface_container_high, surface_container_highest;
    primary_dim, secondary_dim, tertiary_dim, error_dim
);

choices!(RegionKind {
    Cover,
    Info,
    Controls,
    Progress,
    Lyrics,
    Queue
});
choices!(Placement {
    Start,
    End,
    Global,
    Hidden
});
choices!(Alignment {
    Start,
    Center,
    End,
    SpaceBetween
});
choices!(Field {
    None,
    Title,
    Artist,
    AlbumArtist,
    Album,
    Year,
    Format,
    Bitrate,
    Duration,
    Rating,
    PlayCount,
    TrackNumber,
    Custom
});
choices!(Shape {
    Square,
    Rounded,
    Circle
});
choices!(ProgressStyle {
    Hidden,
    Bar,
    ThickBar,
    WaveformSharp,
    WaveformSmooth
});
choices!(BackgroundStyle {
    Surface,
    Black,
    BlurredCover,
    Cover,
    Gradient
});
choices!(Action {
    None,
    Stop,
    PlayPause,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Favorite,
    Lyrics,
    Queue,
    More,
    GoToAlbum,
    GoToArtist,
    Volume,
    SeekBack,
    SeekForward
});
choices!(SlotArea {
    Cover,
    Row,
    Controls,
    TopBar,
    BottomBar
});
choices!(Anchor {
    TopStart,
    TopEnd,
    BottomStart,
    BottomEnd,
    Center,
    Start,
    End
});
section!(Margins {
    #[schemars(range(min = 0, max = 256))]
    horizontal: i32,
    #[schemars(range(min = 0, max = 256))]
    top: i32,
    #[schemars(range(min = 0, max = 256))]
    bottom: i32
});
section!(Region {
    kind: RegionKind,
    visible: bool,
    #[schemars(range(min = 0, max = 100))]
    width_percent: i32,
    placement: Placement,
    alignment: Alignment,
    margins: Margins
});
section!(Row {
    field: Field, custom_text: String, area: SlotArea,
    #[schemars(range(min=1, max=32))] slot: i32,
    #[schemars(range(min=8,max=96))] size: f64,
    #[schemars(range(min=100,max=900))] weight: i32,
    italic: bool, alignment: Alignment,
    #[schemars(range(min=1,max=12))] lines: i32,
    marquee: bool, margins: Margins, icons: Vec<IconSlot>
});
section!(IconSlot {
    area: SlotArea,
    anchor: Anchor,
    #[schemars(range(min = 1, max = 32))]
    slot: i32,
    action: Action,
    visible: bool,
    color: Color
});
section!(Cover {
    shape: Shape,
    #[schemars(range(min = 0, max = 100))]
    radius_percent: i32,
    shadow: bool,
    transition: bool,
    rotate: bool,
    no_crop: bool,
    animated: bool,
    margins: Margins
});
section!(Progress {
    style: ProgressStyle,
    fallback: ProgressStyle,
    margins: Margins,
    show_times: bool,
    show_speed: bool
});
section!(Background {
    style: BackgroundStyle,
    #[schemars(range(min = 0, max = 256))]
    blur: i32,
    #[schemars(range(min = 0, max = 100))]
    overlay_transparency: i32,
    force_black: bool
});
section!(NowPlaying { regions: Vec<Region>, rows: Vec<Row>, icons: Vec<IconSlot>, cover: Cover, progress: Progress, background: Background });
choices!(PageId {
    Home,
    Library,
    Albums,
    Album,
    Artists,
    Artist,
    AlbumArtists,
    Genres,
    Genre,
    Tracks,
    Playlists,
    Playlist,
    Search
});
choices!(View { List, Grid });
choices!(Sort {
    Title,
    Artist,
    Album,
    Year,
    Added,
    Duration,
    Rating,
    PlayCount,
    TrackNumber
});
section!(Page {
    view: View, sort: Sort, descending: bool, columns: Vec<Field>,
    #[schemars(range(min=1,max=24))] grid_columns: i32,
    #[schemars(range(min=32,max=512))] grid_size: i32,
    #[schemars(range(min=0,max=64))] spacing: i32,
    collapse_albums: bool, collapse_artists: bool, collapse_tracks: bool,
    show_about: bool, show_album_quality: bool, show_similar_albums: bool, group_by_release_type: bool,
    #[schemars(range(min=5,max=95))] header_width_percent: i32,
    center_text: bool, show_track_number: bool, show_track_thumbnails: bool, multiline_title: bool,
    show_albums: bool, show_artists: bool, show_album_artists: bool, show_top_tracks: bool,
    #[schemars(range(min=1,max=250))] top_tracks_count: i32, show_composer: bool, two_pane: bool
});
section!(Lists {
    pages: BTreeMap<PageId, Page>, show_count: bool, show_filters: bool, smart_filter_chips: bool,
    invert_sort_arrows: bool, center_grid_text: bool, single_line: bool, favorite_overlay: bool,
    offline_overlay: bool, extra_info: Field, extra_info2: Field, show_favorite_button: bool
});
