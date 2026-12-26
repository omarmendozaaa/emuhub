//! The platforms EmuHub knows: which files count as games and what their
//! boxes look like. Which emulator runs them is up to the user.

/// A supported platform.
#[derive(Debug)]
pub struct Console {
    pub id: &'static str,
    pub name: &'static str,
    pub short: &'static str,
    pub maker: &'static str,
    /// The console's own colour, as sRGB.
    pub accent: [u8; 3],
    pub extensions: &'static [&'static str],
    /// Playlists of the libretro thumbnail server with this console's boxes.
    pub thumbnails: &'static [&'static str],
    /// How many gamepads it takes without extra hardware such as a multitap.
    pub max_players: u8,
    /// Width over height of its boxes, for games without cover art.
    pub box_aspect: f32,
    /// PS3 games are usually extracted folders, not single files.
    pub folder_games: bool,
}

#[allow(clippy::too_many_arguments)]
const fn c(
    id: &'static str,
    name: &'static str,
    short: &'static str,
    maker: &'static str,
    accent: [u8; 3],
    extensions: &'static [&'static str],
    thumbnails: &'static [&'static str],
    max_players: u8,
    box_aspect: f32,
) -> Console {
    Console { id, name, short, maker, accent, extensions, thumbnails, max_players, box_aspect, folder_games: false }
}

pub static CONSOLES: &[Console] = &[
    c("nes", "Nintendo Entertainment System", "NES", "Nintendo", [0xd8, 0x3a, 0x34],
      &["nes", "fds", "unf", "unif", "zip", "7z"],
      &["Nintendo - Nintendo Entertainment System"], 2, 0.72),
    c("snes", "Super Nintendo", "SNES", "Nintendo", [0x8d, 0x7b, 0xe0],
      &["sfc", "smc", "fig", "swc", "bs", "zip", "7z"],
      &["Nintendo - Super Nintendo Entertainment System"], 2, 1.38),
    c("n64", "Nintendo 64", "N64", "Nintendo", [0x2f, 0xa8, 0x5c],
      &["z64", "n64", "v64", "zip", "7z"],
      &["Nintendo - Nintendo 64"], 4, 1.40),
    c("gc", "GameCube", "GC", "Nintendo", [0x7a, 0x68, 0xc8],
      &["iso", "gcm", "rvz", "gcz", "ciso", "wia"],
      &["Nintendo - GameCube"], 4, 0.71),
    c("wii", "Wii", "WII", "Nintendo", [0x4f, 0xb7, 0xd6],
      &["iso", "wbfs", "rvz", "gcz", "ciso", "wia", "wad"],
      &["Nintendo - Wii"], 4, 0.71),
    c("gb", "Game Boy y Game Boy Color", "GB", "Nintendo", [0x9c, 0xae, 0x3a],
      &["gb", "gbc", "zip", "7z"],
      &["Nintendo - Game Boy", "Nintendo - Game Boy Color"], 1, 1.0),
    c("gba", "Game Boy Advance", "GBA", "Nintendo", [0x5a, 0x62, 0xc4],
      &["gba", "zip", "7z"],
      &["Nintendo - Game Boy Advance"], 1, 1.0),
    c("nds", "Nintendo DS", "DS", "Nintendo", [0xa9, 0xb1, 0xba],
      &["nds", "dsi", "zip", "7z"],
      &["Nintendo - Nintendo DS"], 1, 1.12),
    c("ps1", "PlayStation", "PS1", "Sony", [0xb4, 0xb8, 0xc0],
      &["cue", "chd", "pbp", "m3u", "iso", "img", "ecm", "bin"],
      &["Sony - PlayStation"], 2, 1.0),
    c("ps2", "PlayStation 2", "PS2", "Sony", [0x3f, 0x7a, 0xe8],
      &["iso", "chd", "cso", "zso", "gz", "cue", "bin", "elf"],
      &["Sony - PlayStation 2"], 2, 0.70),
    Console {
        id: "ps3", name: "PlayStation 3", short: "PS3", maker: "Sony", accent: [0xd2, 0x4b, 0x45],
        extensions: &["iso"], thumbnails: &["Sony - PlayStation 3"],
        max_players: 4, box_aspect: 0.87, folder_games: true,
    },
    c("psp", "PlayStation Portable", "PSP", "Sony", [0x6f, 0x8f, 0xb8],
      &["iso", "cso", "chd", "pbp"],
      &["Sony - PlayStation Portable"], 1, 0.58),
    c("md", "Mega Drive", "MD", "Sega", [0x3c, 0x6f, 0xb5],
      &["md", "gen", "smd", "bin", "68k", "zip", "7z"],
      &["Sega - Mega Drive - Genesis"], 2, 0.71),
    c("dc", "Dreamcast", "DC", "Sega", [0xe8, 0x7a, 0x2e],
      &["gdi", "cdi", "chd", "m3u", "cue"],
      &["Sega - Dreamcast"], 4, 1.0),
];

/// Looks a console up by its id.
pub fn console(id: &str) -> Option<&'static Console> {
    CONSOLES.iter().find(|c| c.id == id)
}
