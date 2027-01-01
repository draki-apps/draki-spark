mod group_0;
mod group_1;
mod group_2;
mod group_3;
mod group_4;
mod group_5;
mod group_6;

use crate::Emoji;

pub(crate) fn iter() -> impl Iterator<Item = &'static Emoji> {
    group_0::EMOJIS
        .iter()
        .chain(group_1::EMOJIS.iter())
        .chain(group_2::EMOJIS.iter())
        .chain(group_3::EMOJIS.iter())
        .chain(group_4::EMOJIS.iter())
        .chain(group_5::EMOJIS.iter())
        .chain(group_6::EMOJIS.iter())
}

#[cfg(test)]
pub(crate) fn len() -> usize {
    group_0::EMOJIS.len()
        + group_1::EMOJIS.len()
        + group_2::EMOJIS.len()
        + group_3::EMOJIS.len()
        + group_4::EMOJIS.len()
        + group_5::EMOJIS.len()
        + group_6::EMOJIS.len()
}
