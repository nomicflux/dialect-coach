use super::super::{
    dialect::Dialect,
    learning_item::{LearningItem, LearningItemType},
    plan::{LanguagePlan, PlanContent, PlanStatus, PlanStep, StepStatus, StepType},
    *,
};
use crate::models::{
    Explained, Exploratory, Mistake, Translated, partial_learning_item::PartialLearningItem,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

// --- Import DTOs (match YAML) ---

#[derive(Debug, Clone, Deserialize)]
pub struct ImportLanguagePlan {
    pub title: String,
    pub dialect: Dialect,
    pub description: Option<String>,
    pub steps: Vec<ImportPlanStep>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportPlanStep {
    #[serde(default)]
    pub title: String,
    pub step_type: ImportStepType,
    #[serde(default)]
    pub instructions: String,
}

#[derive(Debug, Clone, Deserialize)]

pub enum ImportStepType {
    Learning {
        content: ImportPlanContent,
    },
    Review {
        #[serde(rename = "review_steps")]
        review_steps: Vec<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportPlanContent {
    pub items: Vec<ImportLearningItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportLearningItem {
    #[serde(rename = "item")]
    pub item: ImportPartialLearningItem,
    // Optional overrides
    pub score: Option<u8>,
    pub dialect: Option<Dialect>,
}

#[derive(Debug, Clone, Deserialize)]
pub enum ImportPartialLearningItem {
    Mistake(crate::models::PartialMistake),
    Explanation(crate::models::PartialExplained),
    Translation(crate::models::PartialTranslated),
    Exploration(crate::models::PartialExploratory),
}

impl From<ImportPartialLearningItem> for PartialLearningItem {
    fn from(item: ImportPartialLearningItem) -> Self {
        match item {
            ImportPartialLearningItem::Mistake(m) => PartialLearningItem::Mistake(m),
            ImportPartialLearningItem::Explanation(e) => PartialLearningItem::Explained(e),
            ImportPartialLearningItem::Translation(t) => PartialLearningItem::Translated(t),
            ImportPartialLearningItem::Exploration(e) => PartialLearningItem::Exploratory(e),
        }
    }
}

// --- Intermediate "Hydrated" Structures ---
// These match the structure of LanguagePlan but allow PartialLearningItems

#[derive(Debug, Clone)]
pub struct HydratedLanguagePlan {
    pub id: Uuid,
    pub title: String,
    pub dialect: Dialect,
    pub description: Option<String>,
    pub steps: Vec<HydratedPlanStep>,
    pub created_at: i64,
    pub current_step_index: usize,
    pub status: PlanStatus,
}

#[derive(Debug, Clone)]
pub struct HydratedPlanStep {
    pub id: Uuid,
    pub step_number: usize,
    pub title: String,
    pub step_type: HydratedStepType,
    pub instructions: String,
    pub status: StepStatus,
    pub started_at: Option<i64>,
    pub completed_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum HydratedStepType {
    Learning { content: HydratedPlanContent },
    Review { review_step_ids: Vec<Uuid> },
}

#[derive(Debug, Clone)]
pub struct HydratedPlanContent {
    pub items: Vec<HydratedLearningItem>,
}

#[derive(Debug, Clone)]
pub struct HydratedLearningItem {
    pub item: PartialLearningItem,
    pub score: u8,
    pub dialect: Dialect,
}

impl ImportLanguagePlan {
    /// Converts the raw import format into a "Hydrated" plan.
    /// - Generates UUIDs for the Plan and all Steps.
    /// - Resolves Review step title references to their new UUIDs.
    /// - Sets default values (Status::NotStarted, Score 0, timestamps).
    /// - Propagates the top-level dialect to items that don't specify one.
    pub fn hydrate(self) -> Result<HydratedLanguagePlan, String> {
        // 1. Validate uniquness of step titles (required for reliable linking)
        // Generate IDs first
        let step_ids: Vec<Uuid> = (0..self.steps.len()).map(|_| Uuid::new_v4()).collect();
        let titles = title_ids(&self.steps, &step_ids)?;

        // 2. Build steps
        let dialect = self.dialect;
        let steps = self
            .steps
            .into_iter()
            .zip(step_ids)
            .enumerate()
            .map(|(i, (step, id))| hydrate_step(step, id, i + 1, dialect, &titles))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(HydratedLanguagePlan {
            id: Uuid::new_v4(),
            title: self.title,
            dialect,
            description: self.description,
            steps,
            created_at: chrono::Utc::now().timestamp(),
            current_step_index: 0,
            status: PlanStatus::NotStarted,
        })
    }
}

fn title_ids(steps: &[ImportPlanStep], ids: &[Uuid]) -> Result<HashMap<String, Uuid>, String> {
    let mut titles = HashMap::new();
    for (step, id) in steps.iter().zip(ids) {
        if !step.title.is_empty() && titles.insert(step.title.clone(), *id).is_some() {
            return Err(format!(
                "Duplicate step title found: '{}'. Step titles must be unique for review referencing.",
                step.title
            ));
        }
    }
    Ok(titles)
}

fn hydrate_step(
    step: ImportPlanStep,
    id: Uuid,
    step_number: usize,
    dialect: Dialect,
    titles: &HashMap<String, Uuid>,
) -> Result<HydratedPlanStep, String> {
    Ok(HydratedPlanStep {
        id,
        step_number,
        title: step.title,
        step_type: hydrate_step_type(step.step_type, dialect, titles)?,
        instructions: step.instructions,
        status: StepStatus::NotStarted,
        started_at: None,
        completed_at: None,
    })
}

fn hydrate_step_type(
    step_type: ImportStepType,
    dialect: Dialect,
    titles: &HashMap<String, Uuid>,
) -> Result<HydratedStepType, String> {
    match step_type {
        ImportStepType::Learning { content } => Ok(HydratedStepType::Learning {
            content: HydratedPlanContent {
                items: content
                    .items
                    .into_iter()
                    .map(|w| HydratedLearningItem {
                        item: w.item.into(),
                        score: w.score.unwrap_or(0),
                        dialect: w.dialect.unwrap_or(dialect),
                    })
                    .collect(),
            },
        }),
        ImportStepType::Review { review_steps } => review_steps
            .iter()
            .map(|title| {
                titles
                    .get(title)
                    .copied()
                    .ok_or_else(|| format!("Review step references unknown title: '{}'", title))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|review_step_ids| HydratedStepType::Review { review_step_ids }),
    }
}

// Support converting Hydrated -> Full if all items are fully populated
// (This might happen if the import file provided everything)
impl HydratedLanguagePlan {
    pub fn try_into_plan(self) -> Result<LanguagePlan, String> {
        let steps = self
            .steps
            .into_iter()
            .map(full_step)
            .collect::<Result<Vec<_>, _>>()?;

        Ok(LanguagePlan {
            id: self.id,
            title: self.title,
            dialect: self.dialect,
            description: self.description,
            steps,
            created_at: self.created_at,
            current_step_index: self.current_step_index,
            status: self.status,
        })
    }
}

fn full_step(step: HydratedPlanStep) -> Result<PlanStep, String> {
    Ok(PlanStep {
        id: step.id,
        step_number: step.step_number,
        title: step.title,
        step_type: full_step_type(step.step_type)?,
        instructions: step.instructions,
        status: step.status,
        started_at: step.started_at,
        completed_at: step.completed_at,
    })
}

fn full_step_type(step_type: HydratedStepType) -> Result<StepType, String> {
    match step_type {
        HydratedStepType::Review { review_step_ids } => Ok(StepType::Review { review_step_ids }),
        HydratedStepType::Learning { content } => {
            let items = content
                .items
                .into_iter()
                .map(full_learning_item)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(StepType::Learning {
                content: PlanContent { items },
            })
            // WAIT: StepType::Learning { content: PlanContent { items } }
            // Need to check structure of PlanContent
        }
    }
}

fn full_learning_item(h_item: HydratedLearningItem) -> Result<LearningItem, String> {
    // Check if PartialLearningItem is complete
    Ok(LearningItem {
        item: full_item_type(h_item.item)?,
        score: h_item.score,
        dialect: h_item.dialect,
    })
}

fn full_item_type(item: PartialLearningItem) -> Result<LearningItemType, String> {
    match item {
        PartialLearningItem::Mistake(p) => full_mistake(p),
        PartialLearningItem::Explained(p) => match (p.new_phrase, p.explanation) {
            (Some(np), Some(ex)) => Ok(LearningItemType::Explanation(Explained::new(np, ex))),
            _ => Err("Contains incomplete Explained item".to_string()),
        },
        PartialLearningItem::Translated(p) => match (p.translated_word, p.translated_to) {
            (Some(w), Some(t)) => Ok(LearningItemType::Translation(Translated::new(
                w, t, p.context,
            ))),
            _ => Err("Contains incomplete Translated item".to_string()),
        },
        PartialLearningItem::Exploratory(p) => match (p.point_to_try, p.instructions_for_use) {
            (Some(pt), Some(ins)) => Ok(LearningItemType::Exploration(Exploratory::new(pt, ins))),
            _ => Err("Contains incomplete Exploratory item".to_string()),
        },
    }
}

fn full_mistake(p: crate::models::PartialMistake) -> Result<LearningItemType, String> {
    let category = mistake_category(p.mistake_category.as_deref());
    match (p.specific_mistake, p.correction) {
        (Some(sm), Some(c)) => Ok(LearningItemType::Mistake(Mistake::new(sm, c, category))),
        _ => Err("Contains incomplete Mistake item".to_string()),
    }
}

fn mistake_category(name: Option<&str>) -> MistakeCategory {
    let imported = || "Imported".to_string();
    match name {
        Some("SpellingError") => MistakeCategory::SpellingError {
            context: imported(),
        },
        Some("VocabularyError") => MistakeCategory::VocabularyError {
            context: imported(),
        },
        Some("GrammarError") => MistakeCategory::GrammarError {
            context: imported(),
        },
        Some("DialectUsageError") => MistakeCategory::DialectUsageError {
            context: imported(),
        },
        Some(other) => MistakeCategory::Other {
            context: other.into(),
        },
        None => MistakeCategory::Other {
            context: imported(),
        },
    }
}

// --- Simple Import DTOs (Simplified Human-Readable Format) ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleImportLanguagePlan {
    pub title: String,
    pub dialect: Dialect,
    pub description: Option<String>,
    pub steps: Vec<SimpleImportStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleImportStep {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub instructions: String,
    // User must provide exactly one of these (enforced in conversion)
    pub learning_content: Option<Vec<SimpleLearningItem>>,
    pub review_steps: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleLearningItem {
    pub vocab: Option<String>,
    pub translation: Option<String>,
    pub grammar: Option<String>,
    pub explanation: Option<String>,
}

impl TryFrom<SimpleImportLanguagePlan> for ImportLanguagePlan {
    type Error = String;

    fn try_from(simple: SimpleImportLanguagePlan) -> Result<Self, Self::Error> {
        let steps = simple
            .steps
            .into_iter()
            .enumerate()
            .map(|(i, s)| import_step(i, s))
            .collect::<Result<Vec<_>, _>>()?;

        Ok(ImportLanguagePlan {
            title: simple.title,
            dialect: simple.dialect,
            description: simple.description,
            steps,
        })
    }
}

fn import_step(i: usize, s: SimpleImportStep) -> Result<ImportPlanStep, String> {
    let step_type = match (s.learning_content, s.review_steps) {
        (Some(items), None) => ImportStepType::Learning {
            content: import_content(i, items)?,
        },
        (None, Some(reviews)) => ImportStepType::Review {
            review_steps: reviews,
        },
        (Some(_), Some(_)) => {
            return Err(format!(
                "Step {} has both 'learning_content' and 'review_steps'",
                i + 1
            ));
        }
        (None, None) => {
            return Err(format!(
                "Step {} has neither 'learning_content' nor 'review_steps'",
                i + 1
            ));
        }
    };
    Ok(ImportPlanStep {
        title: s.title,
        step_type,
        instructions: s.instructions,
    })
}

fn import_content(i: usize, items: Vec<SimpleLearningItem>) -> Result<ImportPlanContent, String> {
    let items = items
        .into_iter()
        .map(|item| import_item(i, item))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ImportPlanContent { items })
}

fn import_item(i: usize, item: SimpleLearningItem) -> Result<ImportLearningItem, String> {
    Ok(ImportLearningItem {
        item: partial_item(i, item)?,
        score: None,
        dialect: None, // Will inherit from plan during hydrate
    })
}

fn partial_item(i: usize, item: SimpleLearningItem) -> Result<ImportPartialLearningItem, String> {
    match (item.vocab, item.grammar) {
        (Some(v), None) => Ok(ImportPartialLearningItem::Translation(
            crate::models::PartialTranslated {
                translated_word: item.translation,
                translated_to: Some(v),
                context: None,
            },
        )),
        (None, Some(g)) => Ok(ImportPartialLearningItem::Explanation(
            crate::models::PartialExplained {
                new_phrase: Some(g),
                explanation: item.explanation,
            },
        )),
        (None, None) => Err(format!(
            "Step {} item has neither 'vocab' nor 'grammar'",
            i + 1
        )),
        (Some(_), Some(_)) => Err(format!(
            "Step {} item has both 'vocab' and 'grammar' (must be one)",
            i + 1
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{dialect::Dialect, partial_learning_item::PartialTranslated};

    #[test]
    fn test_hydrate_minimal() {
        let plan = ImportLanguagePlan {
            title: "My Plan".into(),
            dialect: Dialect::SpanishArgentinian,
            description: None,
            steps: vec![ImportPlanStep {
                title: "Step 1".into(),
                step_type: ImportStepType::Learning {
                    content: ImportPlanContent { items: vec![] },
                },
                instructions: "".into(),
            }],
        };

        let hydrated = plan.hydrate().expect("Hydrate failed");
        assert_eq!(hydrated.title, "My Plan");
        assert_eq!(hydrated.dialect, Dialect::SpanishArgentinian);
        assert_eq!(hydrated.steps.len(), 1);
    }

    #[test]
    fn test_hydrate_generates_ids_and_defaults() {
        let plan = ImportLanguagePlan {
            title: "Test".into(),
            dialect: Dialect::EnglishGeneralAmerican,
            description: None,
            steps: vec![ImportPlanStep {
                title: "First".into(),
                step_type: ImportStepType::Learning {
                    content: ImportPlanContent { items: vec![] },
                },
                instructions: "Do it".into(),
            }],
        };

        let hydrated = plan.hydrate().expect("Hydrate failed");
        assert_ne!(hydrated.id, Uuid::nil());
        assert_eq!(hydrated.steps.len(), 1);
        let s1 = &hydrated.steps[0];
        assert_ne!(s1.id, Uuid::nil());
        assert_eq!(s1.step_number, 1);
        assert_eq!(s1.status, StepStatus::NotStarted);
    }

    fn learning_step(title: &str) -> ImportPlanStep {
        ImportPlanStep {
            title: title.into(),
            step_type: ImportStepType::Learning {
                content: ImportPlanContent { items: vec![] },
            },
            instructions: "".into(),
        }
    }

    fn test_plan(steps: Vec<ImportPlanStep>) -> ImportLanguagePlan {
        ImportLanguagePlan {
            title: "Test".into(),
            dialect: Dialect::EnglishGeneralAmerican,
            description: None,
            steps,
        }
    }

    #[test]
    fn test_hydrate_resolves_review_steps() {
        let review = ImportPlanStep {
            title: "Review Time".into(),
            step_type: ImportStepType::Review {
                review_steps: vec!["Learn A".into()],
            },
            instructions: "".into(),
        };
        let plan = test_plan(vec![learning_step("Learn A"), review]);

        let hydrated = plan.hydrate().expect("Hydrate failed");
        let id_a = hydrated.steps[0].id;

        match &hydrated.steps[1].step_type {
            HydratedStepType::Review { review_step_ids } => {
                assert_eq!(review_step_ids.len(), 1);
                assert_eq!(review_step_ids[0], id_a);
            }
            _ => panic!("Wrong step type"),
        }
    }

    #[test]
    fn test_hydrate_fails_on_duplicate_title() {
        let plan = test_plan(vec![learning_step("Dup"), learning_step("Dup")]);
        assert!(plan.hydrate().is_err());
    }

    fn item_without_dialect() -> ImportLearningItem {
        ImportLearningItem {
            item: ImportPartialLearningItem::Translation(PartialTranslated {
                translated_word: Some("W".into()),
                translated_to: None,
                context: None,
            }),
            score: None,
            dialect: None, // Should inherit FrenchParisian
        }
    }

    #[test]
    fn test_hydrate_propagates_dialect() {
        let item = item_without_dialect();
        let step = ImportPlanStep {
            title: "S1".into(),
            step_type: ImportStepType::Learning {
                content: ImportPlanContent { items: vec![item] },
            },
            instructions: "".into(),
        };
        let plan = ImportLanguagePlan {
            dialect: Dialect::FrenchParisian,
            ..test_plan(vec![step])
        };

        let hydrated = plan.hydrate().expect("Hydrate failed");
        if let HydratedStepType::Learning { content } = &hydrated.steps[0].step_type {
            assert_eq!(content.items[0].dialect, Dialect::FrenchParisian);
        } else {
            panic!("Wrong step type");
        }
    }

    fn simple_step(
        title: &str,
        learning_content: Option<Vec<SimpleLearningItem>>,
        review_steps: Option<Vec<String>>,
    ) -> SimpleImportStep {
        SimpleImportStep {
            title: title.into(),
            instructions: "".into(),
            learning_content,
            review_steps,
        }
    }

    fn simple_plan(steps: Vec<SimpleImportStep>) -> SimpleImportLanguagePlan {
        SimpleImportLanguagePlan {
            title: "Simple".into(),
            dialect: Dialect::SpanishChilean,
            description: None,
            steps,
        }
    }

    fn assert_learning_items(step_type: &ImportStepType) {
        let ImportStepType::Learning { content } = step_type else {
            panic!("Expected Learning");
        };
        assert_eq!(content.items.len(), 2);
        match &content.items[0].item {
            ImportPartialLearningItem::Translation(t) => {
                assert_eq!(t.translated_to.as_deref(), Some("hola"));
                assert_eq!(t.translated_word.as_deref(), Some("hello"));
            }
            _ => panic!("Expected Translation"),
        }
        match &content.items[1].item {
            ImportPartialLearningItem::Explanation(e) => {
                assert_eq!(e.new_phrase.as_deref(), Some("subjunctive"));
                assert_eq!(e.explanation.as_deref(), Some("express doubt"));
            }
            _ => panic!("Expected Explanation"),
        }
    }

    #[test]
    fn test_simple_import_conversion() {
        let vocab = SimpleLearningItem {
            vocab: Some("hola".into()),
            translation: Some("hello".into()),
            grammar: None,
            explanation: None,
        };
        let grammar = SimpleLearningItem {
            vocab: None,
            translation: None,
            grammar: Some("subjunctive".into()),
            explanation: Some("express doubt".into()),
        };
        let simple = simple_plan(vec![
            simple_step("S1", Some(vec![vocab, grammar]), None),
            simple_step("Rev", None, Some(vec!["S1".into()])),
        ]);

        let import_plan: ImportLanguagePlan = simple.try_into().expect("Conversion failed");
        assert_eq!(import_plan.steps.len(), 2);

        // Check S1
        assert_learning_items(&import_plan.steps[0].step_type);

        // Check Rev
        match &import_plan.steps[1].step_type {
            ImportStepType::Review { review_steps } => {
                assert_eq!(review_steps[0], "S1");
            }
            _ => panic!("Expected Review"),
        }
    }

    #[test]
    fn test_simple_import_errors() {
        let item_both = SimpleLearningItem {
            vocab: Some("a".into()),
            translation: None,
            grammar: Some("b".into()),
            explanation: None,
        };
        for step in [
            // Error: Both content and review
            simple_step("BadStep", Some(vec![]), Some(vec![])),
            // Error: Neither content nor review
            simple_step("BadStep", None, None),
            // Error: Item has both vocab and grammar
            simple_step("BadStep", Some(vec![item_both]), None),
        ] {
            assert!(ImportLanguagePlan::try_from(simple_plan(vec![step])).is_err());
        }
    }
}
