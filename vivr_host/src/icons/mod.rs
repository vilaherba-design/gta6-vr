//! (0.5.163, `quest_icons`) The Quest controllers' buttons in the game's own on-screen prompts, in
//! place of an Xbox pad's.
//!
//! The game draws a control's prompt as an icon of one Scaleform movie, picked by a number.
//! [`draw`] draws the icons whose button is something else on a Quest's controllers; [`hook`]
//! hands the movie with the new icons to the game. The movie is known by its structure, and nothing
//! of it is kept in this program. What one pad button is changes with what the player does: on foot
//! the right shoulder (cover) is B held, in a vehicle the triggers are the left stick. So there is
//! one look per [`Place`], and the icons on screen show that of the moment.
//!
//! Everything runs inside the game, so it works with any version of vodka-continued (or VODKA),
//! whose own prompts are then left at the Xbox pictures (`LARP_PROMPTS=xbox`). If the program
//! draws other prompts itself, its hook finds ours placed and leaves the movie alone.
//!
//! From vodka-continued 1.1.5 (<https://git.gtahub.st/ClemEsBot1/vodka-continued>,
//! `crates/larp-game/src/prompts.rs` and `prompts/`, GPL-3.0-or-later), a modified version of VODKA
//! by skuza, with work of larp and Darner (tyr0nsur). Changes: the Quest's looks are new; the key
//! caps and the PlayStation symbols are gone; placed by this DLL with its own detour; one movie
//! served, and none unless every look could be drawn. The class names inside the movie are the
//! original's.

use std::collections::{HashMap, HashSet};

use abc::{Abc, Body, Code, SPRITE_ASSET_ANCESTRY};
use gfx::{Change, Contour, Depth, Movie, Placement, Sprite};

mod abc;
mod draw;
mod font;
mod gfx;
mod hook;
mod place;

pub(crate) use hook::{install, tell_if_left_out, tell_shown};
pub(crate) use place::Place;

/// A pad's controls, as far as the icons picture them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    LeftStick,
    RightStick,
    LeftStickUp,
    LeftStickDown,
    LeftStickLeft,
    LeftStickRight,
    RightStickUp,
    RightStickDown,
    RightStickLeft,
    RightStickRight,
    Menu,
    View,
}

/// The settings that change what a button is, as they were when the icons were drawn (the game
/// loads the movie at its start).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    /// `easy_controls`.
    pub easy: bool,
    /// `stick_drive`.
    pub stick_drive: bool,
}

/// The icon numbers and the gamepad controls each one pictures: the
/// numbers in the class names of the icon movie's sprites (game 1.0.2.1),
/// matched to the pictures the game's own icons show.
const ICONS: &[(u32, &[Control])] = {
    use Control as C;
    const LEFT: &[Control] = &[
        C::LeftStickUp,
        C::LeftStickLeft,
        C::LeftStickDown,
        C::LeftStickRight,
    ];
    const RIGHT: &[Control] = &[
        C::RightStickUp,
        C::RightStickLeft,
        C::RightStickDown,
        C::RightStickRight,
    ];
    const PAD: &[Control] = &[C::Up, C::Down, C::Left, C::Right];
    &[
        (4, &[C::Up]),
        (5, &[C::Down]),
        (6, &[C::Left]),
        (7, &[C::Right]),
        (8, PAD),
        (9, PAD),
        (10, &[C::Up, C::Down]),
        (11, &[C::Left, C::Right]),
        (12, &[C::LeftStickUp]),
        (13, &[C::LeftStickDown]),
        (14, &[C::LeftStickLeft]),
        (15, &[C::LeftStickRight]),
        (16, &[C::LeftStick]),
        (17, LEFT),
        (18, &[C::LeftStickUp, C::LeftStickDown]),
        (19, &[C::LeftStickLeft, C::LeftStickRight]),
        (20, LEFT),
        (21, &[C::RightStickUp]),
        (22, &[C::RightStickDown]),
        (23, &[C::RightStickLeft]),
        (24, &[C::RightStickRight]),
        (25, &[C::RightStick]),
        (26, RIGHT),
        (27, &[C::RightStickUp, C::RightStickDown]),
        (28, &[C::RightStickLeft, C::RightStickRight]),
        (29, RIGHT),
        (30, &[C::A]),
        (31, &[C::B]),
        (32, &[C::X]),
        (33, &[C::Y]),
        (34, &[C::LeftShoulder]),
        (35, &[C::LeftTrigger]),
        (36, &[C::RightShoulder]),
        (37, &[C::RightTrigger]),
        (38, &[C::Menu]),
        (39, &[C::View]),
        (58, LEFT),
        (59, RIGHT),
    ]
};

/// A movie with fewer icons than this is not the icon movie.
const FEWEST_ICONS: usize = 20;
/// Controls whose icons the icon movie has besides.
const FACE_BUTTONS: [Control; 4] = [Control::A, Control::B, Control::X, Control::Y];

/// One icon cell: 64 pixels of 20 twips, the size of the game's own icon pictures (1.0.2.1).
const CELL_TWIPS: i32 = 1280;

const WHITE: [u8; 4] = [0xFF; 4];
const BLACK: [u8; 4] = [0, 0, 0, 0xFF];

/// A position in ems, x right; y up from the baseline in a glyph.
type EmPoint = [f64; 2];

/// A character's outline, outer contours clockwise, and how far the pen moves after it.
#[derive(Clone, Debug, PartialEq)]
struct Glyph {
    contours: Vec<Contour<EmPoint>>,
    advance_ems: f64,
}

/// The icon number a class name ends in, after its last `_`.
fn icon_number(name: &[u8]) -> Option<u32> {
    let digits = name.get(name.iter().rposition(|&byte| byte == b'_')? + 1..)?;
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// The shapes a sprite places, back to front, when it is one still frame of
/// placements; `None` when it changes over time or masks.
fn still_shapes(sprite: &Sprite) -> Option<Vec<u16>> {
    let mut placed: Vec<(Depth, u16)> = sprite
        .placements
        .iter()
        .map(|placement| match placement.change {
            Change::Place(character) if placement.frame == 0 => Some((placement.depth, character)),
            Change::Place(_)
            | Change::Mask(_)
            | Change::Replace(_)
            | Change::Modify
            | Change::Remove
            | Change::Unread => None,
        })
        .collect::<Option<_>>()?;
    placed.sort_unstable();
    if placed.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return None;
    }
    Some(placed.into_iter().map(|(_, shape)| shape).collect())
}

/// The controls an icon number pictures.
fn controls(number: u32) -> Option<&'static [Control]> {
    ICONS
        .iter()
        .find(|(known, _)| *known == number)
        .map(|(_, controls)| *controls)
}

/// How many times each character is placed, anywhere in a movie. `None`
/// when a placement does not say what it places.
fn uses(sprites: &[Sprite], timeline: &[Placement]) -> Option<HashMap<u16, u32>> {
    let mut uses = HashMap::new();
    let placements = sprites
        .iter()
        .flat_map(|sprite| &sprite.placements)
        .chain(timeline);
    for placement in placements {
        match placement.change {
            Change::Place(character) | Change::Mask(character) | Change::Replace(character) => {
                *uses.entry(character).or_insert(0) += 1;
            }
            Change::Modify | Change::Remove => {}
            Change::Unread => return None,
        }
    }
    Some(uses)
}

/// Why a movie was not redrawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// It is not the icon movie.
    NotIconMovie,
    /// It is the icon movie, but it places something this module cannot read.
    Unreadable,
    /// It is the icon movie, but no icon of it could be drawn: a glyph is
    /// missing, or a shape is drawn elsewhere too.
    NothingDrawn,
}

/// The icon movie, read: the movie, and each icon that may be drawn anew,
/// as its number and its shapes back to front. An icon is left out when a
/// shape of it is drawn elsewhere too, or is not one shape this module
/// writes.
struct Icons<'a> {
    movie: Movie<'a>,
    icons: Vec<(u32, Vec<u16>)>,
}

/// Reads `movie` as the icon movie.
fn read_icons(movie: &[u8]) -> Result<Icons<'_>, Refusal> {
    let movie = Movie::parse(movie).ok_or(Refusal::NotIconMovie)?;
    // The class table first: it alone tells most movies apart. The first
    // class of each known number names that icon's sprite.
    let mut numbers = HashSet::new();
    let mut wanted: HashMap<u16, u32> = HashMap::new();
    for (sprite, name) in movie.classes().ok_or(Refusal::NotIconMovie)? {
        let Some(number) = icon_number(name).filter(|&n| controls(n).is_some()) else {
            continue;
        };
        if numbers.insert(number) {
            wanted.entry(sprite).or_insert(number);
        }
    }
    let has_icon = |button: Control| {
        ICONS
            .iter()
            .any(|&(number, controls)| controls == [button] && numbers.contains(&number))
    };
    if numbers.len() < FEWEST_ICONS || !FACE_BUTTONS.into_iter().all(has_icon) {
        return Err(Refusal::NotIconMovie);
    }
    if movie.defines_buttons() {
        return Err(Refusal::Unreadable);
    }
    let sprites = movie.sprites().ok_or(Refusal::Unreadable)?;
    let timeline = movie.timeline().ok_or(Refusal::Unreadable)?;
    let uses = uses(&sprites, &timeline).ok_or(Refusal::Unreadable)?;
    let mut icons: Vec<(u32, Vec<u16>)> = sprites
        .iter()
        .filter_map(|sprite| Some((wanted.remove(&sprite.id)?, still_shapes(sprite)?)))
        .collect();
    if icons.iter().filter(|(_, shapes)| shapes.len() >= 2).count() < FEWEST_ICONS {
        return Err(Refusal::NotIconMovie);
    }
    let definitions = movie.shape_counts();
    icons.retain(|(_, shapes)| {
        shapes
            .iter()
            .all(|shape| uses.get(shape) == Some(&1) && definitions.get(shape) == Some(&1))
    });
    Ok(Icons { movie, icons })
}

/// The start of the class name of each icon of the game's icon movie; the icon number follows it.
const ICON_CLASS: &[u8] = b"platform_xbsx.input_icons.Main_Button_";

/// The looks an icon has in the served movie: the game's own, and that of each place.
const LOOKS: [Option<Place>; 5] = [
    None,
    Some(Place::Anywhere),
    Some(Place::OnFoot),
    Some(Place::Driving),
    Some(Place::Grips),
];

/// The package prefix the icon classes of a look are copied under, in place of [`TITLE_PLATFORM`]
/// (of its length).
fn alternate_platform(look: Option<Place>) -> &'static [u8] {
    match look {
        None => b"platform_xbox",
        Some(Place::Anywhere) => b"platform_ques",
        Some(Place::OnFoot) => b"platform_qfoo",
        Some(Place::Driving) => b"platform_qdri",
        Some(Place::Grips) => b"platform_qgri",
    }
}

/// The package prefix of the live icon classes, which hold the look of every place and keep
/// showing the one of now.
const LIVE_PLATFORM: &[u8] = b"platform_live";

/// The class a live icon looks up each frame; the lookup hook answers it with the marker of the
/// place of now.
const LOOK_PROBE: &[u8] = b"larp_look.Current";

/// The markers, in the order of [`Place::ALL`].
const LOOK_MARKERS: [&[u8]; Place::ALL.len()] = [
    b"larp_look.L0",
    b"larp_look.L1",
    b"larp_look.L2",
    b"larp_look.L3",
];

/// The base of the live icon classes.
const LIVE_BASE: &[u8] = b"larp_live.QuestIcon";

/// The package prefix of the game's own icon classes ([`ICON_CLASS`]).
const TITLE_PLATFORM: &[u8] = b"platform_xbsx";
/// The class the game's own icon sprites are bound to in the served movie, once the game's class
/// names are live icons: the icon number follows. As long as [`ICON_CLASS`], in its package.
const BEFORE_CLASS: &[u8] = b"platform_xbsx.input_icons.Main_Before_";
const _: () = assert!(BEFORE_CLASS.len() == ICON_CLASS.len());
/// What the names the game's own icon sprites were exported under end in once those names belong
/// to live icons.
const BEFORE_EXPORT: &[u8] = b".larp_before";

fn before_class(number: u32) -> Vec<u8> {
    [BEFORE_CLASS, number.to_string().as_bytes()].concat()
}

/// The class name of icon `number` under `platform`.
fn icon_class(platform: &[u8], number: u32) -> Vec<u8> {
    let rest = &ICON_CLASS[TITLE_PLATFORM.len()..];
    [platform, rest, number.to_string().as_bytes()].concat()
}

/// An icon number, and the classes of its looks in the order of [`Place::ALL`].
type LiveIcon = (u32, Vec<Vec<u8>>);

/// Defines the live icon classes in `abc`: the markers, the base, and for each of `icons` a live
/// class whose instances hold an instance of that icon in each place's look and show the one whose
/// marker the probe answers with, frame by frame. Those of `title_named` (bits of icon numbers) are
/// defined under the game's own icon class name as well.
fn live_classes(abc: &mut Abc, icons: &[LiveIcon], title_named: u64) -> Option<()> {
    let object = abc.ancestry(&SPRITE_ASSET_ANCESTRY[..1]);
    let sprite = abc.ancestry(&SPRITE_ASSET_ANCESTRY[..6]);
    let markers: Vec<u32> = LOOK_MARKERS
        .iter()
        .map(|marker| abc.class_name(marker))
        .collect::<Option<_>>()?;
    for &marker in &markers {
        let constructor = Body {
            parameters: 0,
            max_stack: 1,
            locals: 1,
            code: Code::new()
                .getlocal(0)
                .pushscope()
                .getlocal(0)
                .constructsuper(0)
                .returnvoid(),
        };
        abc.class(marker, &object, constructor, &[], Vec::new())?;
    }
    let count = markers.len();
    let base = abc.class_name(LIVE_BASE)?;
    let slots: Vec<_> = (0..count)
        .map(|n| abc.qname(b"", format!("larpLook{n}").as_bytes()))
        .collect();
    let probe_slot = abc.qname(b"", b"larpProbe");
    let current_slot = abc.qname(b"", b"larpCurrent");
    let frame = abc.qname(b"", b"larpFrame");
    let add_child = abc.qname(b"", b"addChild");
    let add_listener = abc.qname(b"", b"addEventListener");
    let enter_frame = abc.string(b"enterFrame");
    let domain = abc.qname(b"flash.system", b"ApplicationDomain");
    let current_domain = abc.qname(b"", b"currentDomain");
    let get_definition = abc.qname(b"", b"getDefinition");
    let visible = abc.qname(b"", b"visible");

    // constructor(looks..., probe): an instance of each, added as
    // children; the frame handler run now and on every frame (a weak
    // listener, so the icon is not kept alive by it).
    let mut code = Code::new()
        .getlocal(0)
        .pushscope()
        .getlocal(0)
        .constructsuper(0);
    for (index, &slot) in slots.iter().enumerate() {
        code = code
            .getlocal(0)
            .getlocal(index as u8 + 1)
            .construct(0)
            .setproperty(slot);
    }
    for &slot in &slots {
        code = code
            .getlocal(0)
            .getlocal(0)
            .getproperty(slot)
            .callpropvoid(add_child, 1);
    }
    code = code
        .getlocal(0)
        .getlocal(count as u8 + 1)
        .setproperty(probe_slot);
    code = code
        .getlocal(0)
        .pushstring(enter_frame)
        .getlocal(0)
        .getproperty(frame)
        .pushfalse()
        .pushbyte(0)
        .pushtrue()
        .callpropvoid(add_listener, 5)
        .getlocal(0)
        .pushnull()
        .callpropvoid(frame, 1)
        .returnvoid();
    let constructor = Body {
        parameters: count as u32 + 1,
        max_stack: 8,
        locals: count as u32 + 2,
        code,
    };
    // larpFrame(event): the look picked now is the marker the probe gives;
    // each look's instance is visible when it is that look's, the Xbox one
    // also when the probe gives neither other marker.
    let mut code = Code::new()
        .getlocal(0)
        .pushscope()
        .getlex(domain)
        .getproperty(current_domain)
        .getlocal(0)
        .getproperty(probe_slot)
        .callproperty(get_definition, 1)
        .setlocal(2)
        .getlocal(2)
        .getlocal(0)
        .getproperty(current_slot)
        .strictequals();
    // AVM2 iffalse +1 (relative signed 24-bit offset): skip the one-byte
    // returnvoid only when the marker has changed. Stable icons do a single
    // probe and comparison, with no repeated child visibility writes.
    code.0.extend([0x12, 1, 0, 0]);
    code = code
        .returnvoid()
        .getlocal(0)
        .getlocal(2)
        .setproperty(current_slot);
    for look in 1..count {
        code = code
            .getlocal(0)
            .getproperty(slots[look])
            .getlocal(2)
            .getlex(markers[look])
            .strictequals()
            .setproperty(visible);
    }
    code = code.getlocal(0).getproperty(slots[0]).pushtrue();
    for &marker in &markers[1..] {
        code = code
            .getlocal(2)
            .getlex(marker)
            .strictequals()
            .not()
            .bitand();
    }
    code = code.convert_b().setproperty(visible).returnvoid();
    let on_frame = Body {
        parameters: 1,
        max_stack: 6,
        locals: 3,
        code,
    };
    let mut members = slots;
    members.extend([probe_slot, current_slot]);
    abc.class(
        base,
        &sprite,
        constructor,
        &members,
        vec![(frame, on_frame)],
    )?;

    let mut live_ancestry = sprite.to_vec();
    live_ancestry.push(base);
    for (number, classes) in icons {
        let looks: Vec<u32> = classes
            .iter()
            .map(|class| abc.class_name(class))
            .collect::<Option<_>>()?;
        let probe = abc.string(LOOK_PROBE);
        // The title's own name too, for the icons it makes without the
        // lookup: by its class, or placing the sprite it was exported as.
        let title = title_named & (1u64 << number) != 0;
        for platform in [LIVE_PLATFORM, TITLE_PLATFORM]
            .into_iter()
            .take(1 + usize::from(title))
        {
            let name = abc.class_name(&icon_class(platform, *number))?;
            let mut code = Code::new().getlocal(0).pushscope().getlocal(0);
            for &class in &looks {
                code = code.getlex(class);
            }
            code = code
                .pushstring(probe)
                .constructsuper(count as u32 + 1)
                .returnvoid();
            let constructor = Body {
                parameters: 0,
                max_stack: count as u32 + 2,
                locals: 1,
                code,
            };
            abc.class(name, &live_ancestry, constructor, &[], Vec::new())?;
        }
    }
    Some(())
}

/// `own` (the game's icon movie) served with the icons of `looks` (the same movie with the icons of
/// each of [`Place::ALL`]): its own copy of each icon of every look, exported under that look's
/// [`alternate_platform`], and a live class for each icon ([`LIVE_PLATFORM`]) that shows the look of
/// now, frame by frame. Returned with the numbers of the live icons, as bits. An icon is copied
/// when it is one still frame of shapes of its own.
fn with_looks(
    own: &[u8],
    looks: &[Vec<u8>; Place::ALL.len()],
    layout: Layout,
) -> Result<(Vec<u8>, u64), Refusal> {
    // The one whose own icons are right wherever the player goes: those the game makes without the
    // lookup keep that look.
    let movie = Movie::parse(&looks[Place::Anywhere as usize]).ok_or(Refusal::NotIconMovie)?;
    let read: Vec<Icons> = std::iter::once(own)
        .chain(looks.iter().map(Vec::as_slice))
        .map(read_icons)
        .collect::<Result<_, _>>()?;
    let mut copies = Vec::new();
    let mut numbers = u64::MAX;
    for (look, icons) in LOOKS.into_iter().zip(&read) {
        let mut sprites: HashMap<u32, u16> = HashMap::new();
        for (sprite, name) in icons.movie.classes().ok_or(Refusal::Unreadable)? {
            if let Some(number) = name
                .strip_prefix(ICON_CLASS)
                .and_then(|_| icon_number(name))
            {
                sprites.entry(number).or_insert(sprite);
            }
        }
        let mut copied = 0u64;
        for &(number, _) in icons.icons.iter().filter(|(n, _)| *n < u64::BITS) {
            let Some(&sprite) = sprites.get(&number) else {
                continue;
            };
            copies.push(gfx::SpriteCopy {
                from: &icons.movie,
                sprite,
                class: icon_class(alternate_platform(look), number),
            });
            copied |= 1 << number;
        }
        // (The same icons in every look: they are all drawn from the same movie.)
        numbers &= copied;
    }
    if numbers == 0 {
        return Err(Refusal::NothingDrawn);
    }
    let mut abc = Abc::new();
    for copy in &copies {
        abc.sprite_asset(&copy.class).ok_or(Refusal::Unreadable)?;
    }
    let has = |number: u32| number < u64::BITS && numbers & (1 << number) != 0;
    let live: Vec<LiveIcon> = (0..u64::BITS)
        .filter(|&number| has(number))
        .map(|number| {
            let classes = Place::ALL
                .map(|place| match draw::title_icon(number, place, layout) {
                    Some(other) if has(other) => icon_class(alternate_platform(None), other),
                    _ => icon_class(alternate_platform(Some(place)), number),
                })
                .to_vec();
            (number, classes)
        })
        .collect();
    // The game's own icon classes, and the names its icon sprites are exported under, become live
    // icons as well: hint boxes make icons from those without the lookup, and kept the look the
    // movie was loaded in. The game's sprites keep a class and names of their own.
    let renames: Vec<(Vec<u8>, Vec<u8>)> = live
        .iter()
        .map(|(number, _)| (icon_class(TITLE_PLATFORM, *number), before_class(*number)))
        .collect();
    let renamed = movie.with_classes_renamed(&renames, BEFORE_EXPORT);
    let renamed_movie = renamed.as_ref().and_then(|r| Movie::parse(&r.movie));
    let mut title_named = 0u64;
    let mut symbols = Vec::new();
    if let (Some(renamed), Some(_)) = (&renamed, &renamed_movie) {
        for (class, exports) in &renamed.found {
            let Some(number) = icon_number(class).filter(|&number| has(number)) else {
                continue;
            };
            title_named |= 1 << number;
            symbols.push(gfx::EmptySymbol {
                class: class.clone(),
                exports: exports.clone(),
            });
        }
    }
    live_classes(&mut abc, &live, title_named).ok_or(Refusal::Unreadable)?;
    let abc = abc.do_abc().ok_or(Refusal::Unreadable)?;
    let target = match &renamed_movie {
        Some(renamed) if !symbols.is_empty() => renamed,
        _ => &movie,
    };
    let served = target
        .with_sprite_copies_and_symbols(&copies, &symbols, &abc)
        .ok_or(Refusal::Unreadable)?;
    Ok((served, numbers))
}

/// Hand-built movies for the tests of this module and of its parts.
#[cfg(test)]
pub(crate) mod fixtures {
    use super::gfx::{self, Contour, Edge, Movie, Point};
    use super::{Glyph, ICONS, WHITE};

    pub(crate) const END: u16 = 0;
    pub(crate) const PLACE_OBJECT_2: u16 = 26;
    pub(crate) const DEFINE_SHAPE_3: u16 = 32;
    pub(crate) const DEFINE_SPRITE: u16 = 39;
    pub(crate) const SYMBOL_CLASS: u16 = 76;

    /// The first sprite id the fixtures give.
    pub(crate) const FIRST_SPRITE: u16 = 60_000;

    pub(crate) fn tag(code: u16, body: &[u8]) -> Vec<u8> {
        let mut bytes = ((code << 6) | 0x3F).to_le_bytes().to_vec();
        bytes.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// A placement of `shape` at `depth`, with a matrix.
    pub(crate) fn place(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0b110];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// A placement of `shape` at `depth` as a mask over deeper ones.
    pub(crate) fn mask(depth: u16, shape: u16) -> Vec<u8> {
        let mut body = vec![0x46];
        body.extend(depth.to_le_bytes());
        body.extend(shape.to_le_bytes());
        tag(PLACE_OBJECT_2, &body)
    }

    /// The body a hand-built movie gives the shape `id`.
    pub(crate) fn picture(id: u16) -> Vec<u8> {
        [id.to_le_bytes(), [0xAB, 0xCD]].concat()
    }

    /// A movie of `shapes`, then sprites of their own tags, then a class
    /// table naming characters.
    pub(crate) fn movie(
        shapes: &[u16],
        sprites: &[(u16, Vec<Vec<u8>>)],
        classes: &[(u16, String)],
    ) -> Vec<u8> {
        let mut bytes = b"GFX\x0b\0\0\0\0\0\0\x1e\x01\0".to_vec();
        for &shape in shapes {
            bytes.extend(tag(DEFINE_SHAPE_3, &picture(shape)));
        }
        for (id, own) in sprites {
            let mut body = [id.to_le_bytes(), [0, 0]].concat();
            body.extend(own.concat());
            body.extend(tag(END, &[]));
            bytes.extend(tag(DEFINE_SPRITE, &body));
        }
        let mut table = u16::try_from(classes.len()).unwrap().to_le_bytes().to_vec();
        for (id, name) in classes {
            table.extend(id.to_le_bytes());
            table.extend(name.bytes());
            table.push(0);
        }
        bytes.extend(tag(SYMBOL_CLASS, &table));
        bytes.extend(tag(END, &[]));
        let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
        bytes[4..8].copy_from_slice(&len);
        bytes
    }

    /// Every known icon with three shapes of its own, placed back to
    /// front: 100 times its number, and the two after it.
    pub(crate) fn known_icons() -> Vec<(u32, Vec<u16>)> {
        ICONS
            .iter()
            .map(|&(number, _)| {
                let first = 100 * u16::try_from(number).unwrap();
                (number, vec![first, first + 1, first + 2])
            })
            .collect()
    }

    /// The parts of a movie, for a test to change before it is built.
    pub(crate) struct Parts {
        pub(crate) shapes: Vec<u16>,
        pub(crate) sprites: Vec<(u16, Vec<Vec<u8>>)>,
        pub(crate) classes: Vec<(u16, String)>,
    }

    impl Parts {
        pub(crate) fn movie(&self) -> Vec<u8> {
            movie(&self.shapes, &self.sprites, &self.classes)
        }
    }

    /// The parts of a movie of `icons`, each a sprite placing its shapes at
    /// depths 1, 2 and so on, with a class named for its number.
    pub(crate) fn parts(icons: &[(u32, Vec<u16>)]) -> Parts {
        let mut shapes: Vec<u16> = icons
            .iter()
            .flat_map(|(_, shapes)| shapes.clone())
            .collect();
        shapes.sort_unstable();
        shapes.dedup();
        let sprite = |index: usize| FIRST_SPRITE + u16::try_from(index).unwrap();
        let sprites = icons
            .iter()
            .enumerate()
            .map(|(index, (_, shapes))| {
                let placed = (1..).zip(shapes).map(|(depth, &shape)| place(depth, shape));
                (sprite(index), placed.collect())
            })
            .collect();
        let classes = icons
            .iter()
            .enumerate()
            .map(|(index, (number, _))| {
                (
                    sprite(index),
                    format!("platform_xbsx.input_icons.Main_Button_{number}"),
                )
            })
            .collect();
        Parts {
            shapes,
            sprites,
            classes,
        }
    }

    pub(crate) fn icon_movie(icons: &[(u32, Vec<u16>)]) -> Vec<u8> {
        parts(icons).movie()
    }

    /// A glyph of one square, clockwise with y up.
    pub(super) fn square(_: char) -> Option<Glyph> {
        Some(Glyph {
            contours: vec![Contour {
                start: [0.0, 0.0],
                edges: [[0.0, 0.7], [0.6, 0.7], [0.6, 0.0], [0.0, 0.0]]
                    .map(Edge::Line)
                    .to_vec(),
            }],
            advance_ems: 0.7,
        })
    }

    /// A shape of one rectangle in one colour.
    fn solid(id: u16, rgba: [u8; 4], [left, top, right, bottom]: [i32; 4]) -> gfx::ShapeBody {
        let point = |x, y| Point { x, y };
        let rectangle = Contour {
            start: point(left, top),
            edges: [
                point(right, top),
                point(right, bottom),
                point(left, bottom),
                point(left, top),
            ]
            .map(Edge::Line)
            .to_vec(),
        };
        gfx::shape(id, rgba, &[rectangle]).unwrap()
    }

    /// The fixture icons drawn like the game's: a frame filling the 1280-twip cell, a shape, then
    /// the letter.
    pub(super) fn title_like() -> Vec<u8> {
        let fixture = icon_movie(&known_icons());
        let movie = Movie::parse(&fixture).unwrap();
        let letters = [10, 20, 30, 0xFF];
        let bodies: Vec<_> = known_icons()
            .into_iter()
            .flat_map(|(_, shapes)| {
                [
                    solid(shapes[0], WHITE, [0, 0, 1280, 1280]),
                    solid(shapes[1], letters, [200, 200, 1080, 1080]),
                    solid(shapes[2], letters, [440, 320, 840, 960]),
                ]
            })
            .collect();
        movie.replace_shapes(&bodies).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{icon_movie, known_icons, mask, parts, square, title_like};
    use super::*;

    const LAYOUT: Layout = Layout {
        easy: true,
        stick_drive: true,
    };

    #[test]
    fn the_served_movie_has_every_look_and_live_icons_in_place_of_the_games() {
        let own = title_like();
        let looks = Place::ALL.map(|place| draw::draw(&own, &square, place, LAYOUT).unwrap());
        let (served, numbers) = with_looks(&own, &looks, LAYOUT).unwrap();
        assert!(numbers.count_ones() as usize >= FEWEST_ICONS);
        let movie = Movie::parse(&served).expect("a whole movie, its length in its header");
        let classes = movie.classes().unwrap();
        let sprites = movie.sprites().unwrap();
        let counts = movie.shape_counts();
        let sprite_of = |class: &[u8]| {
            let (id, _) = classes.iter().find(|(_, name)| *name == class)?;
            sprites.iter().find(|sprite| sprite.id == *id)
        };
        for number in (0..u64::BITS).filter(|n| numbers & (1 << n) != 0) {
            for look in LOOKS {
                // A sprite of its own, placing shapes of its own.
                let sprite = sprite_of(&icon_class(alternate_platform(look), number)).unwrap();
                assert!(!sprite.placements.is_empty());
                for placement in &sprite.placements {
                    let Change::Place(shape) = placement.change else {
                        panic!("{look:?} {number}");
                    };
                    assert_eq!(counts.get(&shape), Some(&1), "{look:?} {number}");
                }
            }
            // The game's own class is a live icon now, on a sprite that places nothing; its
            // sprite keeps its look under the name before.
            let live = sprite_of(&icon_class(TITLE_PLATFORM, number)).unwrap();
            assert!(live.placements.is_empty());
            assert!(!sprite_of(&before_class(number))
                .unwrap()
                .placements
                .is_empty());
        }
        let holds = |name: &[u8]| served.windows(name.len()).any(|part| part == name);
        assert!(holds(b"QuestIcon") && holds(b"L3") && !holds(b"larp_look.L4"));
        // (In a vehicle RB is shown as the game's LT: both are in the movie.)
        assert!(holds(
            &icon_class(alternate_platform(None), 35)[b"platform_xbox".len() + 13..]
        ));
    }

    #[test]
    fn what_is_not_the_icon_movie_is_left_alone() {
        let refusal = |movie: &[u8]| read_icons(movie).err();
        assert_eq!(refusal(b"GFX"), Some(Refusal::NotIconMovie));
        let few = &known_icons()[..FEWEST_ICONS - 1];
        assert_eq!(refusal(&icon_movie(few)), Some(Refusal::NotIconMovie));
        let no_a: Vec<_> = known_icons().into_iter().filter(|i| i.0 != 30).collect();
        assert_eq!(refusal(&icon_movie(&no_a)), Some(Refusal::NotIconMovie));
        // Without a letter for them no grip can be drawn; the menu button needs none.
        let drawn = draw::draw(&title_like(), &|_| None, Place::Anywhere, LAYOUT).unwrap();
        let look = |movie: &[u8], id| Movie::parse(movie).unwrap().shape_look(id);
        assert_eq!(look(&drawn, 3400), look(&title_like(), 3400));
        assert_ne!(look(&drawn, 3900), look(&title_like(), 3900));
    }

    #[test]
    fn an_icon_that_is_not_only_shapes_of_its_own_keeps_its_picture() {
        let has = |movie: &[u8], number| {
            let icons = read_icons(movie).unwrap().icons;
            icons.iter().any(|(n, _)| *n == number)
        };
        assert!(has(&icon_movie(&known_icons()), 4));
        let mut shared = known_icons();
        shared[0].1[0] = shared[1].1[0];
        assert!(!has(&icon_movie(&shared), 4) && !has(&icon_movie(&shared), 5));
        let mut masked = parts(&known_icons());
        masked.sprites[0].1[0] = mask(1, 400);
        assert!(!has(&masked.movie(), 4));
    }

    #[test]
    fn a_class_name_gives_the_number_after_its_last_underscore() {
        assert_eq!(icon_number(b"a.Main_Button_36"), Some(36));
        for none in [
            &b"a.Main_Button_"[..],
            b"a.Main_Button_x3",
            b"Main",
            b"a_+3",
        ] {
            assert_eq!(icon_number(none), None);
        }
    }
}
