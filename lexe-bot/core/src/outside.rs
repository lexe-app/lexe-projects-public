//! The outside route: a cloud home's own way to models that run outside a
//! TEE, for an account whose lock is off. Every other request goes to the
//! enclaves that the home's checker verified.
//!
//! The server gives a home the provider's name and never its address, as
//! whoever gives an address can read every prompt. The server also lists the
//! models it offers, and [`OutsideModel::find`] bounds that list, so that no
//! server can send a chat outside that its person meant for an enclave.

use serde::{Deserialize, Serialize};

use crate::ids::ModelId;

/// Who serves the outside route. `lexebot` has each one's address in its own
/// code.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutsideProvider {
    TrustedRouter,
}

/// A model that may take the outside route. A chat on one has the level
/// [`PrivacyLevel::Zdr`](crate::enclave::PrivacyLevel::Zdr), whatever the
/// server says of the model.
#[derive(Debug, Eq, PartialEq)]
pub struct OutsideModel {
    pub id: &'static str,
    /// The reasoning efforts it takes, in the provider's order.
    pub efforts: &'static [&'static str],
    /// Whether it sees the images a message attaches.
    pub sees_images: bool,
}

impl OutsideModel {
    /// Every model that may take the outside route. The server can offer
    /// fewer of them and no other.
    ///
    /// From the provider's public listing, unverified by a request.
    pub const ALL: [Self; 2] = [
        Self {
            id: "anthropic/claude-sonnet-5.5",
            // Its one `zdr` host lists no effort.
            efforts: &[],
            sees_images: true,
        },
        Self {
            id: "openai/gpt-5.2",
            efforts: &["xhigh", "high", "medium", "low", "none"],
            sees_images: true,
        },
    ];

    /// `model`, if it takes the outside route, given the models that the
    /// server lists as run in enclaves. A model in both lists counts as one
    /// in an enclave.
    pub fn find<'a>(
        model: &ModelId,
        tee_models: impl IntoIterator<Item = &'a ModelId>,
    ) -> Option<&'static Self> {
        Self::ALL
            .iter()
            .find(|outside| outside.id == model.0)
            .filter(|_| tee_models.into_iter().all(|tee| tee != model))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn only_the_tables_models_are_outside() {
        let tee = [ModelId::from("glm-5.3")];
        for outside in &OutsideModel::ALL {
            let found = OutsideModel::find(&ModelId::from(outside.id), &tee);
            assert_eq!(found, Some(outside));
        }
        for id in ["glm-5.3", "anthropic/claude-opus-5.5", ""] {
            assert_eq!(OutsideModel::find(&ModelId::from(id), &tee), None);
        }
    }

    /// An effort that the host doesn't list may fail the request.
    #[test]
    fn each_model_takes_the_efforts_its_host_lists() {
        let table = OutsideModel::ALL.map(|model| (model.id, model.efforts));
        let gpt = ["xhigh", "high", "medium", "low", "none"];
        let expected = [
            ("anthropic/claude-sonnet-5.5", &[] as &[&str]),
            ("openai/gpt-5.2", &gpt),
        ];
        assert_eq!(table, expected);
    }

    #[test]
    fn a_model_in_both_lists_counts_as_tee() {
        let [both, outside] =
            OutsideModel::ALL.map(|model| ModelId::from(model.id));
        let tee = [ModelId::from("glm-5.3"), both.clone()];
        assert_eq!(OutsideModel::find(&both, &tee), None);
        assert!(OutsideModel::find(&outside, &tee).is_some());
    }
}
