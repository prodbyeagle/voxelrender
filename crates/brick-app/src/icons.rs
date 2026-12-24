//! The pictures of the menus.

use crate::menu;
use brick_ui::Picture;

#[rustfmt::skip]
mod drawings {
    use super::Picture;

    pub const GLOBE: Picture = Picture([
        "..cccbb..",
        ".cggbbbb.",
        "cgggbbggb",
        "cggggbgGb",
        "bbggGbbbb",
        "bbbgGbbgb",
        "bbbgbbgGb",
        ".bbbbbGb.",
        "..bbbbb..",
    ]);
    /// A hill, cut open.
    pub const HILL: Picture = Picture([
        "...ggg...",
        "..ggggg..",
        "..gGnGgg.",
        "ggGnnnGgg",
        "GGnnnnnGG",
        "nnnsnnnnn",
        "nnnnnnsnn",
        "SnnSSnnnS",
        "SSSSSSSSS",
    ]);
    pub const FIR: Picture = Picture([
        "....g....",
        "...ggG...",
        "..gggGG..",
        "...ggG...",
        "..gggGG..",
        ".ggggGGG.",
        "ggggggGGG",
        "....n....",
        "....n....",
    ]);
    pub const SUN_AND_CLOUD: Picture = Picture([
        "...y.....",
        ".y...y...",
        "...yyy...",
        "y.yyyyy..",
        "..yywww..",
        "..ywwwww.",
        ".wwwwwwww",
        "wwwwwwwww",
        ".sssssss.",
    ]);
    pub const CAMERA: Picture = Picture([
        ".........",
        "...www...",
        "wwwwwwwrw",
        "sssbbbsss",
        "ssbccbbss",
        "ssbcbbbss",
        "ssbbbbbss",
        "sssbbbsss",
        "SSSSSSSSS",
    ]);
    pub const PERSON: Picture = Picture([
        "..nnnnn..",
        "..ntttn..",
        "..tktkt..",
        "..ttttt..",
        "...ppp...",
        ".tpppppt.",
        ".t.ppp.t.",
        "...b.b...",
        "...b.b...",
    ]);
    pub const LOUDSPEAKER: Picture = Picture([
        "....w..c.",
        "...ww...c",
        "wwwww.c.c",
        "wwwww.c.c",
        "wwwww.c.c",
        "sssss.c.c",
        "sssss.c.c",
        "...ss...c",
        "....s..c.",
    ]);
    pub const INFORMATION: Picture = Picture([
        ".ccccccc.",
        "bbbbwbbbb",
        "bbbbbbbbb",
        "bbbwwbbbb",
        "bbbbwbbbb",
        "bbbbwbbbb",
        "bbbwwwbbb",
        "bbbbbbbbb",
        ".bbbbbbb.",
    ]);
    /// Work of three threads, one after the other.
    pub const SPANS: Picture = Picture([
        "pppp.....",
        "pppp.....",
        ".........",
        "..yyyyy..",
        "..yyyyy..",
        ".........",
        ".....cccc",
        ".....cccc",
        ".........",
    ]);
    pub const MONITOR: Picture = Picture([
        "sssssssss",
        "sbbbbbbbs",
        "sbcbbbbbs",
        "sbbbbgbbs",
        "sbbbgggbs",
        "sggggggGs",
        "sssssssss",
        "....S....",
        "..SSSSS..",
    ]);
    pub const GAMEPAD: Picture = Picture([
        ".........",
        ".ww...ww.",
        "wwwwwwwww",
        "wwkwwwrww",
        "wkkkwbwgw",
        "wwkwwwyww",
        "wwwwwwwww",
        "sss...sss",
        ".s.....s.",
    ]);
    pub const EYE: Picture = Picture([
        ".........",
        "..sssss..",
        ".swwwwws.",
        "swwbbbwws",
        "swwbkbwws",
        "swwbbbwws",
        ".swwwwws.",
        "..sssss..",
        ".........",
    ]);
    pub const BULB: Picture = Picture([
        "..yyyyy..",
        ".yywyyyy.",
        ".ywyyyyy.",
        ".yyyyyyy.",
        ".yyyyyyy.",
        "..yyyyy..",
        "...sss...",
        "...SSS...",
        "....s....",
    ]);
    /// The rings of detail around the player.
    pub const RINGS: Picture = Picture([
        "rrrrrrrrr",
        "ryyyyyyyr",
        "rygggggyr",
        "rygbbbgyr",
        "rygbwbgyr",
        "rygbbbgyr",
        "rygggggyr",
        "ryyyyyyyr",
        "rrrrrrrrr",
    ]);
    /// A block with a color for each side.
    pub const CUBE: Picture = Picture([
        "....y....",
        "..yyyyy..",
        "yyyyyyyyy",
        "rryyyyybb",
        "rrrrybbbb",
        "rrrrrbbbb",
        "rrrrrbbbb",
        "..rrrbb..",
        "....r....",
    ]);
    pub const PALETTE: Picture = Picture([
        "..ttttt..",
        ".trttyyt.",
        "ttttttttt",
        "tbttttttt",
        "ttttttgtt",
        "tpttttttt",
        "tttt..tt.",
        ".tott....",
        "..ttt....",
    ]);
    pub const DISTANCE: Picture = Picture([
        ".........",
        "c.......c",
        "c.......c",
        "c.w...w.c",
        "cwwwwwwwc",
        "c.w...w.c",
        "c.......c",
        "c.......c",
        ".........",
    ]);
    pub const SUN: Picture = Picture([
        "....y....",
        ".y.....y.",
        "...yyy...",
        "..yywyy..",
        "y.ywwyy.y",
        "..yyyyy..",
        "...yyy...",
        ".y.....y.",
        "....y....",
    ]);
    /// Stone with gaps in it.
    pub const HOLES: Picture = Picture([
        "sssssssss",
        "s..sssSss",
        "s...ssSss",
        "ss..sssss",
        "sssss..ss",
        "sSss....s",
        "sSsss...s",
        "ssssssSss",
        "sssssssss",
    ]);
    pub const SUNRISE: Picture = Picture([
        "....y....",
        ".y.....y.",
        "...yyy...",
        "..yyyyy..",
        "y.yyyyy.y",
        ".yyyyyyy.",
        "ggggggggg",
        "GGGGGGGGG",
        ".........",
    ]);
    pub const SUNSET: Picture = Picture([
        ".........",
        "...yyy...",
        "..ooooo..",
        ".ooooooo.",
        ".rrrrrrr.",
        "bbbbbbbbb",
        "bbooooobb",
        "bbbbbbbbb",
        ".........",
    ]);
    pub const MOON: Picture = Picture([
        "..mmm....",
        ".mmm...w.",
        "mmm......",
        "mmm....w.",
        "mmm......",
        "mmmm.....",
        ".mmmmmmm.",
        "..mmmmm..",
        ".........",
    ]);
    pub const CLOUD: Picture = Picture([
        ".........",
        "...www...",
        "..wwwww..",
        ".wwwwwwww",
        "wwwwwwwww",
        "wwwwwwwww",
        ".sssssss.",
        ".........",
        ".........",
    ]);
    pub const THUNDER: Picture = Picture([
        "...sss...",
        ".sssssss.",
        "sssssssss",
        "SSSSSSSSS",
        "....yy...",
        "...yy....",
        "..yyyy...",
        "....y....",
        "...y.....",
    ]);
    pub const THUNDER_AT_NIGHT: Picture = Picture([
        ".....mmm.",
        "..SSS.mmm",
        ".SSSSS.mm",
        "SSSSSSSmm",
        "SSSSSSSS.",
        "...yy....",
        "..yyy....",
        "...yy....",
        "...y.....",
    ]);
    pub const FOG: Picture = Picture([
        ".........",
        "..wwwwww.",
        ".........",
        "ssssss...",
        ".........",
        "..wwwwwww",
        ".........",
        ".sssss...",
        ".........",
    ]);
    pub const GHOST: Picture = Picture([
        "..wwwww..",
        ".wwwwwww.",
        ".wkwwwkw.",
        ".wkwwwkw.",
        ".wwwwwww.",
        ".wwwkwww.",
        ".wwwwwww.",
        ".wwwwwww.",
        ".w.w.w.w.",
    ]);
    pub const GRASS: Picture = Picture([
        ".........",
        "......p..",
        "..g..pyp.",
        "g.g.g.p.g",
        "g.gggggg.",
        "ggggggggg",
        "gGggGggGg",
        "nnnnnnnnn",
        "nnnnnnnnn",
    ]);
    pub const TREE: Picture = Picture([
        "...ggg...",
        "..ggggg..",
        ".ggggggg.",
        ".ggggGgg.",
        ".gGgggGG.",
        "..GGGGG..",
        "....n....",
        "....n....",
        "...nnn...",
    ]);
    pub const CHERRY_TREE: Picture = Picture([
        "...ppp...",
        "..ppppp..",
        ".ppwpppp.",
        ".ppppPpp.",
        ".pPpppPP.",
        "..PPPPP..",
        "p...n....",
        "....n..p.",
        "...nnn...",
    ]);
    pub const AUTUMN_TREE: Picture = Picture([
        "...ooo...",
        "..ooooo..",
        ".ooyoooo.",
        ".ooooOoo.",
        ".oOoooOO.",
        "..OOOOO..",
        "....n..o.",
        ".y..n....",
        "...nnn...",
    ]);
    pub const MAGIC_TREE: Picture = Picture([
        "c..vvv...",
        "..vvvvv.c",
        ".vvcvvvv.",
        ".vvvvcvv.",
        ".vcvvvvv.",
        "..VVVVV..",
        "....n....",
        "c...n...c",
        "...nnn...",
    ]);
    pub const SNOWFLAKE: Picture = Picture([
        "....c....",
        ".c..c..c.",
        "..c.c.c..",
        "...ccc...",
        "ccccwcccc",
        "...ccc...",
        "..c.c.c..",
        ".c..c..c.",
        "....c....",
    ]);
    pub const ACACIA: Picture = Picture([
        ".........",
        "..ggggg..",
        "ggggggggg",
        "GGGGGGGGG",
        "..n...n..",
        "...n.n...",
        "....n....",
        "....n....",
        "yyyyyyyyy",
    ]);
    pub const CACTUS: Picture = Picture([
        "....g....",
        "...ggg...",
        "g..gGg..g",
        "g..gGg..g",
        "ggggGgggg",
        "...gGg...",
        "...gGg...",
        "yyyyyyyyy",
        "yyoyyyoyy",
    ]);
    pub const MUSHROOM: Picture = Picture([
        "..rrrrr..",
        ".rwwrrrr.",
        "rrwwrrwwr",
        "rrrrrrwwr",
        "rrrrrrrrr",
        "..wwwww..",
        "...www...",
        "...www...",
        "..wwwww..",
    ]);
    pub const REEDS: Picture = Picture([
        "..n...n..",
        "..n...n..",
        "..n.g.n..",
        "..g.g.g..",
        "..g.g.g.g",
        "g.g.g.g.g",
        ".gg.gg.g.",
        "bbbbbbbbb",
        "cbbbcbbbc",
    ]);
    pub const PALM: Picture = Picture([
        "..gg.gg..",
        ".gggggggg",
        "gg.gng.gg",
        "g..gng..g",
        "....n....",
        "...nn....",
        "...n.....",
        "..nn.....",
        "yyyyyyyyy",
    ]);
    pub const MOUNTAIN: Picture = Picture([
        "....w....",
        "...www...",
        "...wws...",
        "..sswSS..",
        "..ssssS..",
        ".sssssSS.",
        ".ssssSSS.",
        "ssssssSSS",
        "sssssSSSS",
    ]);
    pub const FLOWER: Picture = Picture([
        "...p.p...",
        "..ppppp..",
        ".ppyyypp.",
        "..pyyyp..",
        ".ppyyypp.",
        "..ppppp..",
        "....G....",
        ".gg.G.gg.",
        "..ggGgg..",
    ]);
    pub const PLAY: Picture = Picture([
        "..g......",
        "..ggg....",
        "..gggg...",
        "..ggggg..",
        "..gggggg.",
        "..ggggG..",
        "..ggGG...",
        "..GGG....",
        "..G......",
    ]);
    pub const GEAR: Picture = Picture([
        "...sss...",
        ".s.sss.s.",
        ".sssssss.",
        "sssS.Ssss",
        "sss...sss",
        "sssS.Ssss",
        ".SSSSSSS.",
        ".S.SSS.S.",
        "...SSS...",
    ]);
    pub const HOUSE: Picture = Picture([
        "....r....",
        "...rrr...",
        "..rrrrr..",
        ".rrrrrrr.",
        "rrrrrrrrr",
        ".wwwwwww.",
        ".wbbwnnw.",
        ".wbbwnnw.",
        ".wwwwnnw.",
    ]);
    pub const CROSS: Picture = Picture([
        "rr.....rr",
        "rrr...rrr",
        ".rrr.rrr.",
        "..rrrrr..",
        "...rrr...",
        "..rrrrr..",
        ".rrr.rrr.",
        "rrr...rrr",
        "rr.....rr",
    ]);
    pub const CHECK: Picture = Picture([
        ".........",
        "........g",
        ".......gg",
        "......gg.",
        "g....gg..",
        "gg..gg...",
        ".gggg....",
        "..gg.....",
        ".........",
    ]);
    pub const CORNERS: Picture = Picture([
        "www...www",
        "w.......w",
        "w.......w",
        ".........",
        ".........",
        ".........",
        "w.......w",
        "w.......w",
        "www...www",
    ]);
    pub const RESET: Picture = Picture([
        "..cccc..c",
        ".cc..cc.c",
        "cc....ccc",
        "c....cccc",
        "c........",
        "c.......c",
        "cc.....cc",
        ".cc...cc.",
        "..ccccc..",
    ]);
    pub const UP: Picture = Picture([
        "....g....",
        "...ggg...",
        "..ggggg..",
        ".ggggggg.",
        "...ggg...",
        "...ggg...",
        "...ggg...",
        "...GGG...",
        ".........",
    ]);
    pub const DOWN: Picture = Picture([
        ".........",
        "...ooo...",
        "...ooo...",
        "...ooo...",
        "...ooo...",
        ".ooooooo.",
        "..ooooo..",
        "...ooo...",
        "....O....",
    ]);
    pub const DISK: Picture = Picture([
        "bbbbbbbb.",
        "bbwwwwbbb",
        "bbwwbwbbb",
        "bbwwwwbbb",
        "bbbbbbbbb",
        "bwwwwwwwb",
        "bwssssswb",
        "bwwwwwwwb",
        "bwwwwwwwb",
    ]);
    pub const CLOCK: Picture = Picture([
        "..sssss..",
        ".swwkwws.",
        "swwwkwwws",
        "swwwkwwws",
        "swwwkkkws",
        "swwwwwwws",
        "swwwwwwws",
        ".swwwwws.",
        "..sssss..",
    ]);
}
pub use drawings::*;

/// In the order of [`menu::PAGES`].
pub const PAGES: [Picture; menu::PAGES.len()] = [
    GLOBE,
    HILL,
    FIR,
    SUN_AND_CLOUD,
    CAMERA,
    PERSON,
    LOUDSPEAKER,
    INFORMATION,
    SPANS,
];

/// What a setting can show instead of the finished image, in the order of its names.
pub const VIEWS: [Picture; 8] = [EYE, BULB, RINGS, CUBE, PALETTE, DISTANCE, SUN, HOLES];

/// For the biomes and presets whose names are known. They come from files that anyone can change.
const NAMED: [(&str, Picture); 22] = [
    ("Wiese", GRASS),
    ("Wald", TREE),
    ("Kirschhain", CHERRY_TREE),
    ("Herbstwald", AUTUMN_TREE),
    ("Taiga", FIR),
    ("Schnee", SNOWFLAKE),
    ("Savanne", ACACIA),
    ("Wüste", CACTUS),
    ("Zauberwald", MAGIC_TREE),
    ("Pilzland", MUSHROOM),
    ("Sumpf", REEDS),
    ("Dschungel", PALM),
    ("Gebirge", MOUNTAIN),
    ("Blütenfeld", FLOWER),
    ("Klar", SUN),
    ("Wolkig", CLOUD),
    ("Abendrot", SUNSET),
    ("Morgennebel", FOG),
    ("Sturm", THUNDER),
    ("Nacht", MOON),
    ("Gruselnacht", GHOST),
    ("Sturmnacht", THUNDER_AT_NIGHT),
];

pub fn by_name(name: &str) -> Option<&'static Picture> {
    let found = NAMED.iter().find(|(known, _)| *known == name);
    found.map(|(_, picture)| picture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets;
    use brick_gen::Terrain;

    #[test]
    fn pictures_only_use_colors_that_exist() {
        let named = NAMED.iter().map(|(_, picture)| picture);
        let others = [
            MONITOR, GAMEPAD, SUNRISE, PLAY, GEAR, HOUSE, CROSS, CHECK, CORNERS, RESET, UP, DOWN,
            DISK, CLOCK,
        ];
        for picture in PAGES.iter().chain(&VIEWS).chain(named).chain(&others) {
            assert!(picture.is_valid(), "{picture:?}");
        }
    }

    #[test]
    fn every_view_biome_and_weather_has_a_picture() {
        let views = menu::find("debug_view").unwrap();
        assert_eq!(views.names.len(), VIEWS.len());
        for biome in Terrain::with_seed(1).biomes() {
            assert!(by_name(&biome.name).is_some(), "{}", biome.name);
        }
        let presets = presets::parse(presets::INCLUDED).unwrap();
        for preset in presets.iter().filter(|preset| preset.group == "Wetter") {
            assert!(by_name(&preset.name).is_some(), "{}", preset.name);
        }
    }
}
