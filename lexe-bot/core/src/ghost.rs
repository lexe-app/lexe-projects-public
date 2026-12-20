//! A bot's ghost: the figure it is drawn as, a color and a shape, each from
//! a small closed set. Records name each value, so what is offered may
//! change, but a value's name never does. A value no longer offered is
//! still drawn, and a reader draws a value it doesn't know as its fallback.

use lexe_crypto::rng::{Crng, RngExt};
use serde::{Deserialize, Serialize};

use crate::log::Lossless;

/// How a bot is drawn. A copy writes back a color or a shape that it
/// doesn't know unchanged.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Ghost {
    pub color: Lossless<GhostColor>,
    pub shape: Lossless<GhostShape>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GhostColor {
    Lime,
    Aqua,
    Sky,
    Blue,
    Ink,
    Orchid,
    Plum,
    Pink,
    /// A color this version doesn't know.
    #[serde(other)]
    Unknown,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GhostShape {
    Round,
    Tall,
    Wide,
    Square,
    Waves,
    Points,
    /// A shape this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl Ghost {
    pub fn new(color: GhostColor, shape: GhostShape) -> Self {
        Self {
            color: color.into(),
            shape: shape.into(),
        }
    }

    /// The ghost a home gives a new bot: a random one of the offered pairs
    /// that rank best beside `taken`, the account's live bots' ghosts. A
    /// pair ranks first by whether no bot has it, then by whether no bot has
    /// its color, then by whether no bot has its shape.
    pub fn pick<'a>(
        taken: impl IntoIterator<Item = &'a Ghost>,
        rng: &mut impl Crng,
    ) -> Self {
        let best = Self::best(taken);
        let (color, shape) = best[rng.gen_range_usize(0..best.len())];
        Self::new(color, shape)
    }

    /// The ghost a picker suggests for a new bot: the first offered of the
    /// pairs [`Self::pick`] picks from, so that the suggestion stays put.
    pub fn suggest<'a>(taken: impl IntoIterator<Item = &'a Ghost>) -> Self {
        let (color, shape) = Self::best(taken)[0];
        Self::new(color, shape)
    }

    /// Whether its color or its shape is one this version doesn't know.
    pub fn holds_unknown(&self) -> bool {
        *self.color == GhostColor::Unknown || *self.shape == GhostShape::Unknown
    }

    /// The offered pairs that rank best for a new bot beside `taken`, as
    /// [`Self::pick`] ranks them, in the order offered. Never empty.
    fn best<'a>(
        taken: impl IntoIterator<Item = &'a Ghost>,
    ) -> Vec<(GhostColor, GhostShape)> {
        let taken = taken
            .into_iter()
            .map(|ghost| (*ghost.color, *ghost.shape))
            .collect::<Vec<_>>();
        let rank = |(color, shape)| {
            (
                !taken.contains(&(color, shape)),
                taken.iter().all(|(c, _)| *c != color),
                taken.iter().all(|(_, s)| *s != shape),
            )
        };
        let offered = GhostColor::OFFERED.iter().flat_map(|color| {
            GhostShape::OFFERED
                .iter()
                .map(move |shape| (*color, *shape))
        });
        let top = offered.clone().map(rank).max().expect("Ghosts are offered");
        offered.filter(|pair| rank(*pair) == top).collect()
    }
}

impl GhostColor {
    /// The colors a picker offers and a home picks from, in the order
    /// offered.
    pub const OFFERED: &[Self] = &[
        Self::Lime,
        Self::Aqua,
        Self::Sky,
        Self::Blue,
        Self::Ink,
        Self::Orchid,
        Self::Plum,
        Self::Pink,
    ];
}

impl GhostShape {
    /// The shapes a picker offers and a home picks from, in the order
    /// offered.
    pub const OFFERED: &[Self] = &[
        Self::Round,
        Self::Tall,
        Self::Wide,
        Self::Square,
        Self::Waves,
        Self::Points,
    ];
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::FastRng;
    use serde_json::json;

    use super::{GhostColor::*, GhostShape::*, *};

    /// A new bot's ghost is a pair no bot has, of a color no bot has, then
    /// of a shape no bot has: a suggestion the first such, in the order
    /// offered, and a pick any of them.
    #[test]
    fn pick_prefers_an_unused_pair() {
        let ghost = Ghost::new;
        assert_eq!(Ghost::suggest([]), ghost(Lime, Round));

        // A color and a shape no bot has, before either alone.
        let taken = [ghost(Lime, Round), ghost(Aqua, Tall)];
        assert_eq!(Ghost::suggest(&taken), ghost(Sky, Wide));
        let mut rng = FastRng::from_u64(1);
        for _ in 0..50 {
            let picked = Ghost::pick(&taken, &mut rng);
            assert!(GhostColor::OFFERED[2..].contains(&*picked.color));
            assert!(GhostShape::OFFERED[2..].contains(&*picked.shape));
        }

        // Every color taken: a shape no bot has, on the first color.
        let round = GhostColor::OFFERED.iter().map(|c| ghost(*c, Round));
        let round = round.collect::<Vec<_>>();
        assert_eq!(Ghost::suggest(&round), ghost(Lime, Tall));

        // Every pair taken: any pair.
        let every = GhostColor::OFFERED.iter().flat_map(|color| {
            GhostShape::OFFERED
                .iter()
                .map(|shape| ghost(*color, *shape))
        });
        let every = every.collect::<Vec<_>>();
        assert_eq!(Ghost::suggest(&every), ghost(Lime, Round));

        // An unknown value takes nothing offered.
        let unknown = [ghost(GhostColor::Unknown, GhostShape::Unknown)];
        assert_eq!(Ghost::suggest(&unknown), ghost(Lime, Round));
    }

    /// A ghost of a color and a shape this version doesn't know reads them
    /// as unknown, and writes them back as it read them, as does a copy
    /// that changes the color alone.
    #[test]
    fn an_unknown_ghost_writes_back_as_read() {
        let later = json!({ "color": "unknown_teal", "shape": "unknown_moon" });
        let mut ghost = serde_json::from_value::<Ghost>(later.clone()).unwrap();
        assert_eq!(*ghost.color, GhostColor::Unknown);
        assert_eq!(*ghost.shape, GhostShape::Unknown);
        assert!(ghost.holds_unknown());
        assert_eq!(serde_json::to_value(&ghost).unwrap(), later);

        ghost.color = Pink.into();
        assert!(ghost.holds_unknown());
        let json = serde_json::to_value(&ghost).unwrap();
        assert_eq!(json, json!({ "color": "pink", "shape": "unknown_moon" }));
        assert!(!Ghost::new(Pink, Tall).holds_unknown());
    }
}
