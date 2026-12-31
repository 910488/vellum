//! Chooses the Codex model that stands in for a chat model.

/// A model the pool can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolModel {
    pub slug: String,
    pub efforts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenModel {
    pub slug: String,
    pub effort: Option<String>,
}

/// Ends the slugs of the models in Work chats, such as `gpt-6.2-sol-wm`.
const WORK_SUFFIX: &str = "-wm";

/// Which of several models of one version stands in, best first.
const FAMILIES: [&str; 4] = ["sol", "terra", "astra", "luna"];

/// Weakest first. `ultra` is left out on purpose: Codex takes it as leave to
/// hand work to other agents, which a chat answer must never do.
const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// `available` is in the catalog's own order, preferred first. `None` only
/// when it is empty.
pub fn choose_model(
    chat_model: &str,
    thinking_effort: Option<&str>,
    available: &[PoolModel],
) -> Option<ChosenModel> {
    let chat_model = chat_model.strip_suffix(WORK_SUFFIX).unwrap_or(chat_model);
    let asked = ModelName::parse(chat_model);
    let model = asked
        .as_ref()
        .and_then(|asked| closest_version(asked, available))
        .or_else(|| default_model(available))?;
    let lane = asked.map_or("", |asked| asked.suffix);
    Some(ChosenModel {
        slug: model.slug.clone(),
        effort: supported_effort(wanted_effort(lane, thinking_effort), &model.efforts),
    })
}

/// A slug such as `gpt-6-2-thinking` (chat) or `gpt-6.2-sol` (Codex).
struct ModelName<'a> {
    major: u32,
    minor: u32,
    /// The chat lane or the Codex family; empty when the slug ends at the version.
    suffix: &'a str,
}

impl<'a> ModelName<'a> {
    fn parse(slug: &'a str) -> Option<Self> {
        let rest = slug.strip_prefix("gpt-")?;
        let (version, suffix) = rest.split_once('-').unwrap_or((rest, ""));
        if let Some((major, minor)) = version.split_once('.') {
            return Some(Self {
                major: major.parse().ok()?,
                minor: minor.parse().ok()?,
                suffix,
            });
        }
        let major = version.parse().ok()?;
        let (second, after) = suffix.split_once('-').unwrap_or((suffix, ""));
        Some(match second.parse() {
            Ok(minor) => Self {
                major,
                minor,
                suffix: after,
            },
            Err(_) => Self {
                major,
                minor: 0,
                suffix,
            },
        })
    }
}

/// The asked version, or the newest one of the same generation before it. An
/// asked family stands in for itself where it can.
fn closest_version<'m>(asked: &ModelName<'_>, available: &'m [PoolModel]) -> Option<&'m PoolModel> {
    let candidates = available
        .iter()
        .filter_map(|model| Some((ModelName::parse(&model.slug)?, model)))
        .filter(|(name, _)| name.major == asked.major && name.minor <= asked.minor)
        .collect::<Vec<_>>();
    let minor = candidates.iter().map(|(name, _)| name.minor).max()?;
    candidates
        .into_iter()
        .filter(|(name, _)| name.minor == minor)
        .min_by_key(|(name, _)| {
            let is_asked = FAMILIES.contains(&asked.suffix) && name.suffix == asked.suffix;
            (!is_asked, family_rank(name.suffix))
        })
        .map(|(_, model)| model)
}

fn family_rank(family: &str) -> usize {
    FAMILIES
        .iter()
        .position(|known| *known == family)
        .unwrap_or(FAMILIES.len())
}

fn default_model(available: &[PoolModel]) -> Option<&PoolModel> {
    available
        .iter()
        .find(|model| ModelName::parse(&model.slug).is_some_and(|name| name.suffix == FAMILIES[0]))
        .or_else(|| available.first())
}

fn wanted_effort(lane: &str, thinking_effort: Option<&str>) -> &'static str {
    match (lane, thinking_effort) {
        ("pro", _) => "max",
        ("instant", _) => "low",
        (_, Some("zero" | "min")) => "low",
        (_, Some("extended")) => "high",
        (_, Some("xhigh")) => "xhigh",
        (_, Some("max" | "ultra")) => "max",
        _ => "medium",
    }
}

/// The strongest supported effort up to `wanted`, else the weakest above it.
fn supported_effort(wanted: &str, supported: &[String]) -> Option<String> {
    let rank = |effort: &str| EFFORTS.iter().position(|known| *known == effort);
    let wanted = rank(wanted)?;
    let ranks = supported
        .iter()
        .filter_map(|effort| rank(effort))
        .collect::<Vec<_>>();
    let below = ranks.iter().filter(|rank| **rank <= wanted).max();
    below
        .or_else(|| ranks.iter().min())
        .map(|rank| EFFORTS[*rank].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(slug: &str, efforts: &[&str]) -> PoolModel {
        PoolModel {
            slug: slug.into(),
            efforts: efforts.iter().map(|effort| (*effort).into()).collect(),
        }
    }

    fn catalog() -> Vec<PoolModel> {
        let all = ["low", "medium", "high", "xhigh", "max", "ultra"];
        [
            "gpt-6.3-astra",
            "gpt-6.2-astra",
            "gpt-6.2-sol",
            "gpt-6.1-terra",
            "gpt-6.1-sol",
            "gpt-6-astra",
            "gpt-6-luna",
            "gpt-5.6-luna",
        ]
        .into_iter()
        .map(|slug| model(slug, &all))
        .collect()
    }

    fn chosen(chat_model: &str, effort: Option<&str>) -> (String, String) {
        let chosen = choose_model(chat_model, effort, &catalog()).unwrap();
        (chosen.slug, chosen.effort.unwrap())
    }

    #[test]
    fn a_chat_model_runs_on_the_closest_version_that_is_not_newer() {
        for (chat, codex) in [
            ("gpt-6-2", "gpt-6.2-sol"),
            ("gpt-6-2-thinking", "gpt-6.2-sol"),
            ("gpt-6-2-thinking-mini", "gpt-6.2-sol"),
            ("gpt-6.2-thinking", "gpt-6.2-sol"),
            ("gpt-6-1-pro", "gpt-6.1-sol"),
            // Only one family of this version exists.
            ("gpt-6-3", "gpt-6.3-astra"),
            // No version of its own: the newest one before it.
            ("gpt-6-9-instant", "gpt-6.3-astra"),
            // Without a minor number the slug means the first release.
            ("gpt-6", "gpt-6-astra"),
            ("gpt-6-thinking", "gpt-6-astra"),
            ("gpt-5-8", "gpt-5.6-luna"),
            // Everything else of that generation is newer, so the default.
            ("gpt-5-1-thinking", "gpt-6.2-sol"),
            // No model of that generation at all.
            ("gpt-7-1", "gpt-6.2-sol"),
            ("gpt-4-1", "gpt-6.2-sol"),
        ] {
            assert_eq!(chosen(chat, None).0, codex, "{chat}");
        }
    }

    #[test]
    fn a_work_model_runs_on_its_own_family() {
        for (work, codex) in [
            ("gpt-6.2-sol-wm", "gpt-6.2-sol"),
            ("gpt-6.2-astra-wm", "gpt-6.2-astra"),
            ("gpt-6.1-terra-wm", "gpt-6.1-terra"),
            ("gpt-6-astra-wm", "gpt-6-astra"),
            ("gpt-6-luna-wm", "gpt-6-luna"),
            ("gpt-5.6-luna-wm", "gpt-5.6-luna"),
            ("gpt-6-2-wm", "gpt-6.2-sol"),
            // The family is missing in this version.
            ("gpt-6.2-luna-wm", "gpt-6.2-sol"),
            ("gpt-6.1-nova-wm", "gpt-6.1-sol"),
        ] {
            assert_eq!(
                chosen(work, None),
                (codex.into(), "medium".into()),
                "{work}"
            );
        }
        assert_eq!(chosen("gpt-6-astra-wm", Some("ultra")).1, "max");
        assert_eq!(chosen("gpt-6-2-pro-wm", None).1, "max");
        assert_eq!(chosen("gpt-6-2-instant-wm", None).1, "low");
    }

    #[test]
    fn slugs_without_a_version_choose_the_default_model() {
        for chat in [
            "auto",
            "auto-wm",
            "-wm",
            "gpt-instant-fallback",
            "gpt-4o",
            "gpt-",
            "o9-pro",
            "research",
            "",
            "gpt-99999999999-1",
        ] {
            assert_eq!(
                chosen(chat, None),
                ("gpt-6.2-sol".into(), "medium".into()),
                "{chat}"
            );
        }
    }

    #[test]
    fn the_default_is_the_first_sol_or_else_the_first_model() {
        let without_sol = [
            model("gpt-6.3-astra", &["low"]),
            model("gpt-6-luna", &["low"]),
        ];
        let chosen = choose_model("auto", None, &without_sol).unwrap();
        assert_eq!(chosen.slug, "gpt-6.3-astra");
        assert_eq!(choose_model("auto", None, &[]), None);
        assert_eq!(choose_model("gpt-6-2", None, &[]), None);
    }

    #[test]
    fn an_unknown_family_of_the_right_version_beats_an_older_version() {
        let available = [
            model("gpt-6.1-sol", &["low"]),
            model("gpt-6.2-nova", &["low"]),
        ];
        assert_eq!(
            choose_model("gpt-6-2", None, &available).unwrap().slug,
            "gpt-6.2-nova"
        );
    }

    #[test]
    fn thinking_effort_and_lane_set_the_effort() {
        for (chat, thinking, effort) in [
            ("gpt-6-2-thinking", None, "medium"),
            ("gpt-6-2-thinking", Some("standard"), "medium"),
            ("gpt-6-2-thinking", Some("something-new"), "medium"),
            ("gpt-6-2-thinking", Some("extended"), "high"),
            ("gpt-6-2-thinking", Some("xhigh"), "xhigh"),
            ("gpt-6-2-thinking", Some("max"), "max"),
            ("gpt-6-2-thinking", Some("ultra"), "max"),
            ("gpt-6-2-thinking", Some("min"), "low"),
            ("gpt-6-2-thinking", Some("zero"), "low"),
            ("gpt-6-2-instant", None, "low"),
            ("gpt-6-2-instant", Some("extended"), "low"),
            ("gpt-6-2-pro", None, "max"),
            ("gpt-6-2-pro", Some("standard"), "max"),
            ("auto", Some("extended"), "high"),
        ] {
            assert_eq!(chosen(chat, thinking).1, effort, "{chat} {thinking:?}");
        }
    }

    #[test]
    fn the_effort_is_one_the_model_supports_and_never_ultra() {
        for (thinking, supported, effort) in [
            (Some("max"), &["low", "medium", "high"][..], Some("high")),
            (Some("max"), &["low", "ultra"][..], Some("low")),
            (Some("ultra"), &["ultra", "high"][..], Some("high")),
            // Nothing as weak as asked for: the weakest there is.
            (Some("min"), &["xhigh", "high"][..], Some("high")),
            (None, &["none", "xhigh"][..], Some("none")),
            (None, &["ultra"][..], None),
            (None, &["brand-new"][..], None),
            (None, &[][..], None),
        ] {
            let available = [model("gpt-6.2-sol", supported)];
            assert_eq!(
                choose_model("gpt-6-2", thinking, &available)
                    .unwrap()
                    .effort
                    .as_deref(),
                effort,
                "{thinking:?} {supported:?}"
            );
        }
    }
}
