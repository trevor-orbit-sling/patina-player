use super::*;

pub(super) fn player(cfg: &Node, r: &mut Report) -> Result<NowPlaying> {
    for (key, legacy, portrait) in [
        ("landscape", false, false),
        ("landscapeConfiguration", true, false),
        ("portrait", false, true),
        ("portraitConfiguration", true, true),
    ] {
        let n = cfg.at(key);
        if n.v.is_null() || n.v.as_object().is_some_and(|v| v.is_empty()) {
            continue;
        }
        if !n.v.is_object() {
            return Err(Error::invalid(format!(
                "{}: expected layout object",
                n.path
            )));
        }
        let player = if legacy {
            legacy_player(&n, r)
        } else {
            modern_player(&n, r)
        };
        if portrait {
            r.mark(
                &n,
                Outcome::Approximated,
                "adapted portrait layout because landscape is absent",
            );
        }
        return Ok(player);
    }
    Err(Error::invalid(
        "now playing style needs a landscape or portrait configuration",
    ))
}

fn margins(n: &Node, r: &mut Report, modern: bool) -> Option<Margins> {
    if !n.v.is_object() {
        return None;
    }
    let num = |key: &str, r: &mut Report| {
        n.at(&if modern {
            format!("{key}Dp")
        } else {
            key.into()
        })
        .number(r, "layout margin", 0, 256)
    };
    Some(Margins {
        horizontal: num("horizontal", r),
        top: num("top", r),
        bottom: num("bottom", r),
    })
}
fn alignment(v: &Value) -> Option<Alignment> {
    Some(match v.as_str()? {
        "start" | "left" => Alignment::Start,
        "center" => Alignment::Center,
        "end" | "right" => Alignment::End,
        "space-between" => Alignment::SpaceBetween,
        _ => return None,
    })
}
fn action(v: &Value) -> Option<Action> {
    let a = v.as_str()?.split_once('.').map_or(v.as_str()?, |(_, a)| a);
    Some(match a {
        "none" => Action::None,
        "play-pause" => Action::PlayPause,
        "skip-previous" => Action::Previous,
        "skip-next" => Action::Next,
        "shuffle" => Action::Shuffle,
        "repeat" => Action::Repeat,
        "favorite" => Action::Favorite,
        "lyrics" | "lyrics-chapters" => Action::Lyrics,
        "queue" | "now-playing-queue" => Action::Queue,
        "more-action" => Action::More,
        "goto-album" => Action::GoToAlbum,
        "goto-artist" => Action::GoToArtist,
        "volume" => Action::Volume,
        "stop" => Action::Stop,
        _ => return None,
    })
}
fn anchor(v: &Value) -> Option<Anchor> {
    Some(match v.as_str()?.rsplit('.').next()? {
        "top-start" => Anchor::TopStart,
        "top-end" => Anchor::TopEnd,
        "bottom-start" => Anchor::BottomStart,
        "bottom-end" => Anchor::BottomEnd,
        "center" => Anchor::Center,
        "start" => Anchor::Start,
        "end" => Anchor::End,
        _ => return None,
    })
}
fn modern_icons(n: &Node, r: &mut Report, area: SlotArea) -> Vec<IconSlot> {
    n.items()
        .take(32)
        .enumerate()
        .filter_map(|(i, wrapper)| {
            let slot = if wrapper.v.get("slot").is_some() {
                wrapper.at("slot")
            } else {
                wrapper.clone()
            };
            let action = slot.at("action").read(r, "desktop action", action)?;
            let position = slot.at("identity");
            let anchor = position.read(r, "cover corner", anchor).or_else(|| {
                wrapper
                    .at("alignment")
                    .read(r, "row icon alignment", anchor)
            });
            let index = position
                .read(r, "icon slot number", |v| {
                    v.as_str()?
                        .rsplit('.')
                        .next()?
                        .parse::<i32>()
                        .ok()
                        .filter(|v| (1..=32).contains(v))
                })
                .unwrap_or(i as i32 + 1);
            let color = slot
                .sub("presentation/iconAppearance/iconColor/customArgb")
                .read(r, "fixed icon colour", super::appearance::seed);
            Some(IconSlot {
                area: Some(area),
                slot: Some(index),
                anchor,
                action: Some(action),
                color,
                visible: slot.at("visibility").read(r, "icon visibility", |v| {
                    match v.as_str()? {
                        "hidden" => Some(false),
                        "visible" => Some(true),
                        _ => None,
                    }
                }),
            })
        })
        .collect()
}
fn field(v: &Value) -> Option<Field> {
    Some(match v.as_str()? {
        "none" => Field::None,
        "title" | "track" => Field::Title,
        "album" => Field::Album,
        "album-artist" => Field::AlbumArtist,
        "artist" | "track-artist" => Field::Artist,
        "year" => Field::Year,
        "format" => Field::Format,
        "bitrate" => Field::Bitrate,
        "custom" => Field::Custom,
        "duration" => Field::Duration,
        "track-number" => Field::TrackNumber,
        _ => return None,
    })
}
// Only a literal or a single supported field binding survives conversion. Never interpret templates.
fn custom(row: &mut Row, n: &Node, r: &mut Report, fallback: Field) {
    if row.field != Some(Field::Custom) {
        return;
    }
    let Some(s) = n.v.as_str() else {
        row.field = Some(fallback);
        return;
    };
    if let Some(binding) = s
        .strip_prefix('%')
        .and_then(|s| s.strip_suffix('%'))
        .and_then(|s| field(&Value::from(s)))
    {
        row.field = Some(binding);
        r.mark(n, Outcome::Converted, "single metadata binding");
    } else if plain(s) && !s.is_empty() {
        row.custom_text = n.text(r, "literal row label");
    } else {
        row.field = Some(fallback);
        r.mark(
            n,
            Outcome::Approximated,
            "desktop metadata field replaces custom expression",
        );
    }
}
fn fallback(i: usize) -> Field {
    [Field::Title, Field::Artist, Field::Album, Field::Format]
        .get(i)
        .copied()
        .unwrap_or(Field::None)
}
fn modern_rows(n: &Node, r: &mut Report, area: SlotArea) -> Vec<Row> {
    n.items()
        .take(32)
        .enumerate()
        .map(|(i, slot)| {
            let t = slot.at("text");
            let id = slot
                .at("identity")
                .read(r, "text slot number", |v| {
                    v.as_str()?
                        .rsplit('.')
                        .next()?
                        .parse::<i32>()
                        .ok()
                        .filter(|v| (1..=32).contains(v))
                })
                .unwrap_or(i as i32 + 1);
            let size = t.sub("typography/fontSizeSp");
            let mut row = Row {
                area: Some(area),
                slot: Some(id),
                field: t.at("source").read(r, "row metadata binding", field),
                size: size.approx(r, "font size in desktop logical pixels", |v| {
                    Some(v.as_f64()?.clamp(8., 96.))
                }),
                weight: t
                    .sub("typography/fontWeight")
                    .number(r, "font weight", 100, 900),
                italic: t.sub("typography/italic").flag(r, "italic"),
                alignment: t
                    .sub("layout/horizontalAlignment")
                    .read(r, "row alignment", alignment),
                lines: t.sub("layout/lines/count").number(r, "line count", 1, 12),
                margins: margins(&t.sub("layout/margins"), r, true),
                marquee: t
                    .sub("layout/overflow")
                    .read(r, "marquee", |v| match v.as_str()? {
                        "marquee" => Some(true),
                        "ellipsis" | "clip" => Some(false),
                        _ => None,
                    }),
                icons: Some(modern_icons(&slot.at("actionSlots"), r, SlotArea::Row)),
                ..Default::default()
            };
            custom(&mut row, &t.sub("content/customText"), r, fallback(i));
            row
        })
        .collect()
}
fn style(v: &Value) -> Option<ProgressStyle> {
    Some(match v.as_str()? {
        "hidden" | "none" => ProgressStyle::Hidden,
        "basic" | "bar" => ProgressStyle::Bar,
        "thick" => ProgressStyle::ThickBar,
        "waveform" | "waveform-sharp" => ProgressStyle::WaveformSharp,
        "waveform-smooth" => ProgressStyle::WaveformSmooth,
        _ => return None,
    })
}
fn modern_player(n: &Node, r: &mut Report) -> NowPlaying {
    let e = if n.v.get("expanded").is_some() {
        n.at("expanded")
    } else {
        n.clone()
    };
    let bg = e.at("background");
    let pres = e.sub("cover/presentation");
    let seek = e.sub("auxiliary/seek");
    let mut rows = modern_rows(&e.sub("controls/textSlots"), r, SlotArea::Row);
    let order = e.sub("controls/layout/order");
    let mut positions = BTreeMap::new();
    for (index, item) in order.items().enumerate() {
        let id = item
            .v
            .as_str()
            .and_then(|s| s.strip_prefix("control-text."))
            .and_then(|s| s.parse::<i32>().ok());
        if let Some(slot) = id.filter(|id| rows.iter().any(|row| row.slot == Some(*id))) {
            positions.insert(slot, index);
            r.mark(&item, Outcome::Converted, "text row order");
        }
    }
    rows.sort_by_key(|row| {
        positions
            .get(&row.slot.unwrap_or_default())
            .copied()
            .unwrap_or(usize::MAX)
    });
    rows.extend(modern_rows(&e.sub("cover/textSlots"), r, SlotArea::Cover));
    let mut icons = vec![];
    for (path, area) in [
        ("cover/slots", SlotArea::Cover),
        ("controls/main/slots", SlotArea::Controls),
        ("bars/top/slots", SlotArea::TopBar),
        ("bars/bottom/slots", SlotArea::BottomBar),
    ] {
        icons.extend(modern_icons(&e.sub(path), r, area));
    }
    let mut regions = vec![];
    let layout = n.at("layout");
    for (key, kind) in [
        ("cover", RegionKind::Cover),
        ("controls", RegionKind::Controls),
        ("queue", RegionKind::Queue),
        ("lyrics", RegionKind::Lyrics),
    ] {
        let placement = layout
            .at("placements")
            .at(key)
            .read(r, "desktop region placement", |v| {
                Some(match v.as_str()? {
                    "start" => Placement::Start,
                    "end" => Placement::End,
                    "global" => Placement::Global,
                    "hidden" => Placement::Hidden,
                    _ => return None,
                })
            });
        let mut region = Region {
            kind: Some(kind),
            placement,
            ..Default::default()
        };
        let dimensions = layout.at("dimensions");
        region.width_percent =
            dimensions
                .at(&format!("{key}Percent"))
                .number(r, "region width", 0, 100);
        if matches!(kind, RegionKind::Queue | RegionKind::Lyrics) {
            region.margins = margins(&dimensions.at(&format!("{key}Margins")), r, true);
        }
        if kind == RegionKind::Cover {
            region.visible =
                pres.sub("layout/style")
                    .read(r, "cover visibility", |v| match v.as_str()? {
                        "visible" => Some(true),
                        "hidden" => Some(false),
                        _ => None,
                    });
        }
        if kind == RegionKind::Controls {
            region.visible = e
                .sub("controls/layout/hidden")
                .flag(r, "controls visibility")
                .map(|hidden| !hidden);
            region.alignment =
                e.sub("controls/layout/rowAlignment")
                    .read(r, "controls alignment", alignment);
            region.margins = margins(&e.sub("controls/layout/margins"), r, true);
        }
        let order_key = if placement == Some(Placement::End) {
            "rightOrder"
        } else {
            "leftOrder"
        };
        let index = layout
            .at(order_key)
            .items()
            .enumerate()
            .find(|(_, item)| item.v == key)
            .map(|(i, item)| {
                r.mark(&item, Outcome::Converted, "region order in its pane");
                i
            })
            .unwrap_or(usize::MAX);
        regions.push((index, region));
    }
    regions.sort_by_key(|(index, _)| *index);
    let mut progress = Progress {
        style: seek.sub("behavior/style").read(r, "progress style", style),
        fallback: seek
            .sub("behavior/missingWaveformStyle")
            .read(r, "waveform fallback", style),
        margins: margins(&seek.sub("layout/margins"), r, true),
        ..Default::default()
    };
    if progress.fallback.is_none() {
        progress.fallback =
            seek.sub("behavior/missingWaveformStyle")
                .approx(r, "desktop bar fallback", |v| {
                    matches!(v.as_str(), Some("keep" | "wave")).then_some(ProgressStyle::Bar)
                });
    }
    for (key, dest) in [
        ("showTimes", &mut progress.show_times),
        ("showSpeed", &mut progress.show_speed),
    ] {
        *dest = seek
            .at("label")
            .at(key)
            .read(r, "progress label visibility", |v| match v.as_str()? {
                "always" => Some(true),
                "none" => Some(false),
                _ => None,
            });
    }
    let mut background = Background {
        style: bg.at("style").read(r, "background style", |v| {
            Some(match v.as_str()? {
                "solid" | "surface" => BackgroundStyle::Surface,
                "black" => BackgroundStyle::Black,
                "blur" | "blurred-cover" => BackgroundStyle::BlurredCover,
                "cover" => BackgroundStyle::Cover,
                "gradient" => BackgroundStyle::Gradient,
                _ => return None,
            })
        }),
        blur: bg.at("blurLevel").number(r, "background blur", 0, 256),
        overlay_transparency: bg.at("protectionTransparencyPercent").number(
            r,
            "overlay transparency",
            0,
            100,
        ),
        ..Default::default()
    };
    if background.style.is_none() {
        background.style = bg
            .at("style")
            .approx(r, "artwork glow uses blurred cover", |v| {
                (v == "glow").then_some(BackgroundStyle::BlurredCover)
            });
    }
    let shape = pres.sub("shape/idle");
    let mut cover = Cover {
        shape: shape.at("source").read(r, "cover shape", |v| {
            Some(match v.as_str()? {
                "round" => Shape::Circle,
                "rounded" | "custom" => Shape::Rounded,
                "square" => Shape::Square,
                _ => return None,
            })
        }),
        radius_percent: shape.sub("customCorners/topStartPercent").approx(
            r,
            "one corner radius applies to the whole cover",
            |v| Some(v.as_i64()?.clamp(0, 100) as i32),
        ),
        animated: pres.at("preferAnimated").flag(r, "prefer animated artwork"),
        no_crop: pres.at("noCrop").flag(r, "preserve artwork aspect ratio"),
        shadow: pres.at("dropShadow").flag(r, "cover shadow"),
        transition: pres.at("changeAnimation").flag(r, "cover transition"),
        margins: margins(&pres.sub("layout/margins"), r, true),
        ..Default::default()
    };
    cover.rotate = pres
        .at("rotation")
        .read(r, "rotate artwork", |v| match v.as_str()? {
            "disabled" => Some(false),
            "enabled" | "vinyl" | "clockwise" => Some(true),
            _ => None,
        });
    NowPlaying {
        regions: Some(regions.into_iter().map(|(_, region)| region).collect()),
        rows: Some(rows),
        icons: Some(icons),
        cover: Some(cover),
        progress: Some(progress),
        background: Some(background),
    }
}

fn legacy_progress(v: &Value) -> Option<ProgressStyle> {
    Some(match v.as_i64()? {
        0 => ProgressStyle::Hidden,
        1 => ProgressStyle::Bar,
        2 => ProgressStyle::ThickBar,
        7 | 8 => ProgressStyle::WaveformSharp,
        9 | 10 => ProgressStyle::WaveformSmooth,
        11 => ProgressStyle::Bar,
        _ => return None,
    })
}
fn legacy_icon(n: &Node, r: &mut Report, area: SlotArea, index: i32) -> Option<IconSlot> {
    let act = n
        .at("action")
        .approx(r, "nearest desktop action for Android button ID", |v| {
            let code = v.as_i64()?;
            Some(match (area, code) {
                (_, 0) => Action::None,
                (SlotArea::Controls, 1) => Action::PlayPause,
                (SlotArea::Controls, 3) => Action::Previous,
                (SlotArea::Controls, 4) => Action::Next,
                (SlotArea::Controls, 40) => Action::Shuffle,
                (SlotArea::Controls, 41) => Action::Repeat,
                (_, 27) => Action::Favorite,
                _ => return None,
            })
        })?;
    Some(IconSlot {
        area: Some(area),
        slot: Some(index),
        action: Some(act),
        anchor: if area == SlotArea::Cover {
            [
                Anchor::TopStart,
                Anchor::TopEnd,
                Anchor::BottomStart,
                Anchor::BottomEnd,
            ]
            .get((index - 1) as usize)
            .copied()
        } else {
            None
        },
        ..Default::default()
    })
}
fn legacy_row(n: &Node, r: &mut Report, area: SlotArea, i: i32) -> Option<Row> {
    if !n.v.is_object() {
        return None;
    }
    let mut row = Row {
        area: Some(area),
        slot: Some(i),
        field: n.at("text").read(r, "row field", |v| {
            Some(match v.as_i64()? {
                0 => Field::None,
                1 => Field::Title,
                2 => Field::Album,
                3 => Field::Artist,
                100 => Field::Custom,
                _ => return None,
            })
        }),
        size: n
            .at("size")
            .approx(r, "type scale relative to 16 desktop pixels", |v| {
                Some((v.as_f64()? * 16.).clamp(8., 96.))
            }),
        weight: n.at("style").approx(r, "closest desktop font weight", |v| {
            Some(match v.as_i64()? {
                0 => 400,
                1 => 500,
                2 => 600,
                3 => 700,
                _ => return None,
            })
        }),
        lines: n
            .at("lineCount")
            .approx(r, "absolute number of text lines", |v| {
                Some(v.as_i64()?.unsigned_abs().clamp(1, 12) as i32)
            }),
        alignment: n
            .at("position")
            .approx(r, "desktop horizontal alignment", |v| {
                Some(match v.as_i64()? {
                    0 => Alignment::Start,
                    1 => Alignment::Center,
                    2 => Alignment::End,
                    4 => Alignment::SpaceBetween,
                    _ => return None,
                })
            }),
        marquee: n
            .at("ellipsis")
            .approx(r, "desktop overflow behaviour", |v| {
                Some(match v.as_i64()? {
                    0 | 1 => false,
                    2 => true,
                    _ => return None,
                })
            }),
        margins: margins(&n.at("margins"), r, false),
        icons: Some(
            (1..=3)
                .filter_map(|index| {
                    legacy_icon(&n.at(&format!("icon{index}")), r, SlotArea::Row, index)
                })
                .collect(),
        ),
        ..Default::default()
    };
    custom(&mut row, &n.at("customText"), r, fallback((i - 1) as usize));
    Some(row)
}
fn legacy_player(n: &Node, r: &mut Report) -> NowPlaying {
    let mut rows = vec![];
    for (prefix, area, count) in [
        ("controlText", SlotArea::Row, 6),
        ("coverText", SlotArea::Cover, 3),
    ] {
        let mut slots = (1..=count)
            .filter_map(|i| legacy_row(&n.at(&format!("{prefix}{i}")), r, area, i))
            .collect::<Vec<_>>();
        if area == SlotArea::Row {
            let mut order = BTreeMap::new();
            for (i, entry) in n.at("controlsOrder").items().enumerate() {
                if let Some(id) = entry.v.as_i64().filter(|v| (10..=15).contains(v)) {
                    order.insert((id - 9) as i32, i);
                    r.mark(&entry, Outcome::Approximated, "Android text row order");
                }
            }
            slots.sort_by_key(|row| {
                order
                    .get(&row.slot.unwrap_or_default())
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        rows.extend(slots);
    }
    let mut icons = vec![];
    for (prefix, area, count) in [
        ("coverArtButton", SlotArea::Cover, 4),
        ("controlButton", SlotArea::Controls, 7),
        ("topBarButton", SlotArea::TopBar, 7),
        ("bottomBarButton", SlotArea::BottomBar, 7),
    ] {
        icons.extend(
            (1..=count).filter_map(|i| legacy_icon(&n.at(&format!("{prefix}{i}")), r, area, i)),
        );
    }
    let mut regions = vec![];
    for (id, kind, key) in [
        (0, RegionKind::Cover, "landscapeCoverArtPosition"),
        (1, RegionKind::Controls, "landscapeControlsPosition"),
        (2, RegionKind::Queue, "landscapeQueuePosition"),
        (3, RegionKind::Lyrics, "landscapeLyricsPosition"),
    ] {
        let placement = n
            .at(key)
            .approx(r, "Android landscape region placement", |v| {
                Some(match v.as_i64()? {
                    0 => Placement::Global,
                    1 => Placement::Start,
                    2 => Placement::End,
                    3 => Placement::Hidden,
                    _ => return None,
                })
            });
        let order_key = if placement == Some(Placement::End) {
            "landscapeRightOrder"
        } else {
            "landscapeLeftOrder"
        };
        let order = n
            .at(order_key)
            .items()
            .enumerate()
            .find(|(_, v)| v.v.as_i64() == Some(id))
            .map(|(i, item)| {
                r.mark(&item, Outcome::Approximated, "Android region order");
                i
            })
            .unwrap_or(usize::MAX);
        let mut region = Region {
            kind: Some(kind),
            placement,
            ..Default::default()
        };
        let size_key = key.replace("Position", "Percent");
        region.width_percent = n.at(&size_key).number(r, "region width", 0, 100);
        if matches!(kind, RegionKind::Queue | RegionKind::Lyrics) {
            region.margins = margins(&n.at(&key.replace("Position", "Margins")), r, false);
        }
        if kind == RegionKind::Controls {
            region.visible = n
                .at("controlsHidden")
                .flag(r, "controls visibility")
                .map(|hidden| !hidden);
            region.margins = margins(&n.at("controlsMargins"), r, false);
        }
        regions.push((order, region));
    }
    regions.sort_by_key(|(i, _)| *i);
    let cover = Cover {
        radius_percent: n.at("coverArtRoundedCornerPercent").number(
            r,
            "cover corner percentage",
            0,
            100,
        ),
        shadow: n.at("coverArtDropShadow").flag(r, "cover shadow"),
        transition: n.at("coverArtChangeAnimation").flag(r, "cover transition"),
        rotate: n.at("coverArtRotation").approx(
            r,
            "rotation preset reduced to enabled or disabled",
            |v| Some(v.as_i64()? != 0),
        ),
        animated: n
            .at("coverArtPreferAnimated")
            .flag(r, "prefer animated artwork"),
        no_crop: n.at("coverArtNoCrop").flag(r, "keep artwork aspect ratio"),
        margins: margins(&n.at("coverArtMargins"), r, false),
        ..Default::default()
    };
    let progress = Progress {
        style: n
            .at("sliderStyle")
            .approx(r, "nearest desktop progress style", legacy_progress),
        fallback: n.at("sliderStyleMissingWaveForm").approx(
            r,
            "nearest desktop fallback style",
            legacy_progress,
        ),
        margins: margins(&n.at("sliderMargins"), r, false),
        show_times: n
            .at("sliderShowTimes")
            .approx(r, "time visibility", |v| Some(v.as_i64()? != 0)),
        show_speed: n
            .at("sliderShowSpeed")
            .approx(r, "speed visibility", |v| Some(v.as_i64()? != 0)),
    };
    let background = Background {
        style: n
            .at("backgroundStyle")
            .approx(r, "nearest desktop background", |v| {
                Some(match v.as_i64()? {
                    0 | 1 => BackgroundStyle::Surface,
                    2 => BackgroundStyle::Black,
                    3 => BackgroundStyle::Cover,
                    4..=12 => BackgroundStyle::BlurredCover,
                    _ => return None,
                })
            }),
        blur: n
            .at("backgroundBlurLevel")
            .number(r, "background blur", 0, 256),
        overlay_transparency: n.at("backgroundProtectionTransparency").number(
            r,
            "overlay transparency",
            0,
            100,
        ),
        force_black: n
            .at("backgroundProtectionBlack")
            .flag(r, "black background overlay"),
    };
    NowPlaying {
        rows: Some(rows),
        icons: Some(icons),
        regions: Some(regions.into_iter().map(|(_, v)| v).collect()),
        cover: Some(cover),
        progress: Some(progress),
        background: Some(background),
    }
}
