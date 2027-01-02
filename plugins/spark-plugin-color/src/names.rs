//! CSS Color Level 4 named colors plus `transparent`.

use super::parse::{Rgba, from_bytes};

pub const CSS_NAMED: &[(&str, u32, u8)] = &[
    ("aliceblue", 0xF0F8FF, 255),
    ("antiquewhite", 0xFAEBD7, 255),
    ("aqua", 0x00FFFF, 255),
    ("aquamarine", 0x7FFFD4, 255),
    ("azure", 0xF0FFFF, 255),
    ("beige", 0xF5F5DC, 255),
    ("bisque", 0xFFE4C4, 255),
    ("black", 0x000000, 255),
    ("blanchedalmond", 0xFFEBCD, 255),
    ("blue", 0x0000FF, 255),
    ("blueviolet", 0x8A2BE2, 255),
    ("brown", 0xA52A2A, 255),
    ("burlywood", 0xDEB887, 255),
    ("cadetblue", 0x5F9EA0, 255),
    ("chartreuse", 0x7FFF00, 255),
    ("chocolate", 0xD2691E, 255),
    ("coral", 0xFF7F50, 255),
    ("cornflowerblue", 0x6495ED, 255),
    ("cornsilk", 0xFFF8DC, 255),
    ("crimson", 0xDC143C, 255),
    ("cyan", 0x00FFFF, 255),
    ("darkblue", 0x00008B, 255),
    ("darkcyan", 0x008B8B, 255),
    ("darkgoldenrod", 0xB8860B, 255),
    ("darkgray", 0xA9A9A9, 255),
    ("darkgreen", 0x006400, 255),
    ("darkgrey", 0xA9A9A9, 255),
    ("darkkhaki", 0xBDB76B, 255),
    ("darkmagenta", 0x8B008B, 255),
    ("darkolivegreen", 0x556B2F, 255),
    ("darkorange", 0xFF8C00, 255),
    ("darkorchid", 0x9932CC, 255),
    ("darkred", 0x8B0000, 255),
    ("darksalmon", 0xE9967A, 255),
    ("darkseagreen", 0x8FBC8F, 255),
    ("darkslateblue", 0x483D8B, 255),
    ("darkslategray", 0x2F4F4F, 255),
    ("darkslategrey", 0x2F4F4F, 255),
    ("darkturquoise", 0x00CED1, 255),
    ("darkviolet", 0x9400D3, 255),
    ("deeppink", 0xFF1493, 255),
    ("deepskyblue", 0x00BFFF, 255),
    ("dimgray", 0x696969, 255),
    ("dimgrey", 0x696969, 255),
    ("dodgerblue", 0x1E90FF, 255),
    ("firebrick", 0xB22222, 255),
    ("floralwhite", 0xFFFAF0, 255),
    ("forestgreen", 0x228B22, 255),
    ("fuchsia", 0xFF00FF, 255),
    ("gainsboro", 0xDCDCDC, 255),
    ("ghostwhite", 0xF8F8FF, 255),
    ("gold", 0xFFD700, 255),
    ("goldenrod", 0xDAA520, 255),
    ("gray", 0x808080, 255),
    ("green", 0x008000, 255),
    ("greenyellow", 0xADFF2F, 255),
    ("grey", 0x808080, 255),
    ("honeydew", 0xF0FFF0, 255),
    ("hotpink", 0xFF69B4, 255),
    ("indianred", 0xCD5C5C, 255),
    ("indigo", 0x4B0082, 255),
    ("ivory", 0xFFFFF0, 255),
    ("khaki", 0xF0E68C, 255),
    ("lavender", 0xE6E6FA, 255),
    ("lavenderblush", 0xFFF0F5, 255),
    ("lawngreen", 0x7CFC00, 255),
    ("lemonchiffon", 0xFFFACD, 255),
    ("lightblue", 0xADD8E6, 255),
    ("lightcoral", 0xF08080, 255),
    ("lightcyan", 0xE0FFFF, 255),
    ("lightgoldenrodyellow", 0xFAFAD2, 255),
    ("lightgray", 0xD3D3D3, 255),
    ("lightgreen", 0x90EE90, 255),
    ("lightgrey", 0xD3D3D3, 255),
    ("lightpink", 0xFFB6C1, 255),
    ("lightsalmon", 0xFFA07A, 255),
    ("lightseagreen", 0x20B2AA, 255),
    ("lightskyblue", 0x87CEFA, 255),
    ("lightslategray", 0x778899, 255),
    ("lightslategrey", 0x778899, 255),
    ("lightsteelblue", 0xB0C4DE, 255),
    ("lightyellow", 0xFFFFE0, 255),
    ("lime", 0x00FF00, 255),
    ("limegreen", 0x32CD32, 255),
    ("linen", 0xFAF0E6, 255),
    ("magenta", 0xFF00FF, 255),
    ("maroon", 0x800000, 255),
    ("mediumaquamarine", 0x66CDAA, 255),
    ("mediumblue", 0x0000CD, 255),
    ("mediumorchid", 0xBA55D3, 255),
    ("mediumpurple", 0x9370DB, 255),
    ("mediumseagreen", 0x3CB371, 255),
    ("mediumslateblue", 0x7B68EE, 255),
    ("mediumspringgreen", 0x00FA9A, 255),
    ("mediumturquoise", 0x48D1CC, 255),
    ("mediumvioletred", 0xC71585, 255),
    ("midnightblue", 0x191970, 255),
    ("mintcream", 0xF5FFFA, 255),
    ("mistyrose", 0xFFE4E1, 255),
    ("moccasin", 0xFFE4B5, 255),
    ("navajowhite", 0xFFDEAD, 255),
    ("navy", 0x000080, 255),
    ("oldlace", 0xFDF5E6, 255),
    ("olive", 0x808000, 255),
    ("olivedrab", 0x6B8E23, 255),
    ("orange", 0xFFA500, 255),
    ("orangered", 0xFF4500, 255),
    ("orchid", 0xDA70D6, 255),
    ("palegoldenrod", 0xEEE8AA, 255),
    ("palegreen", 0x98FB98, 255),
    ("paleturquoise", 0xAFEEEE, 255),
    ("palevioletred", 0xDB7093, 255),
    ("papayawhip", 0xFFEFD5, 255),
    ("peachpuff", 0xFFDAB9, 255),
    ("peru", 0xCD853F, 255),
    ("pink", 0xFFC0CB, 255),
    ("plum", 0xDDA0DD, 255),
    ("powderblue", 0xB0E0E6, 255),
    ("purple", 0x800080, 255),
    ("rebeccapurple", 0x663399, 255),
    ("red", 0xFF0000, 255),
    ("rosybrown", 0xBC8F8F, 255),
    ("royalblue", 0x4169E1, 255),
    ("saddlebrown", 0x8B4513, 255),
    ("salmon", 0xFA8072, 255),
    ("sandybrown", 0xF4A460, 255),
    ("seagreen", 0x2E8B57, 255),
    ("seashell", 0xFFF5EE, 255),
    ("sienna", 0xA0522D, 255),
    ("silver", 0xC0C0C0, 255),
    ("skyblue", 0x87CEEB, 255),
    ("slateblue", 0x6A5ACD, 255),
    ("slategray", 0x708090, 255),
    ("slategrey", 0x708090, 255),
    ("snow", 0xFFFAFA, 255),
    ("springgreen", 0x00FF7F, 255),
    ("steelblue", 0x4682B4, 255),
    ("tan", 0xD2B48C, 255),
    ("teal", 0x008080, 255),
    ("thistle", 0xD8BFD8, 255),
    ("tomato", 0xFF6347, 255),
    ("transparent", 0x000000, 0),
    ("turquoise", 0x40E0D0, 255),
    ("violet", 0xEE82EE, 255),
    ("wheat", 0xF5DEB3, 255),
    ("white", 0xFFFFFF, 255),
    ("whitesmoke", 0xF5F5F5, 255),
    ("yellow", 0xFFFF00, 255),
    ("yellowgreen", 0x9ACD32, 255),
];

pub fn css_named_color(input: &str) -> Option<Rgba> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > 24 || !trimmed.is_ascii() {
        return None;
    }
    let mut buf = [0_u8; 24];
    for (dst, src) in buf.iter_mut().zip(trimmed.bytes()) {
        *dst = src.to_ascii_lowercase();
    }
    let key = std::str::from_utf8(&buf[..trimmed.len()]).ok()?;
    let index = CSS_NAMED
        .binary_search_by_key(&key, |(name, _, _)| *name)
        .ok()?;
    let (_, rgb, alpha) = CSS_NAMED[index];
    Some(from_bytes(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        alpha,
    ))
}

pub fn named_prefix_matches<'a>(prefix: &str) -> Vec<(&'a str, Rgba)> {
    let trimmed = prefix.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Vec::new();
    }
    CSS_NAMED
        .iter()
        .filter(|(name, _, _)| named_prefix_hit(name, trimmed))
        .take(8)
        .map(|(name, rgb, alpha)| {
            (
                *name,
                from_bytes(
                    ((rgb >> 16) & 0xFF) as u8,
                    ((rgb >> 8) & 0xFF) as u8,
                    (rgb & 0xFF) as u8,
                    *alpha,
                ),
            )
        })
        .collect()
}

fn named_prefix_hit(name: &str, prefix: &str) -> bool {
    let mut nb = name.bytes();
    for pb in prefix.bytes() {
        let Some(b) = nb.next() else {
            return false;
        };
        let p = pb.to_ascii_lowercase();
        if b == p {
            continue;
        }
        // Treat "grey" and "gray" interchangeably without allocating.
        let grey_match = (b == b'e' && p == b'a') || (b == b'a' && p == b'e');
        if !grey_match {
            return false;
        }
    }
    true
}
