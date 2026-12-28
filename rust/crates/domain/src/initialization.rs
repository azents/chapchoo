//! Declarative work for connecting or already-running agent executions.
//! Initial setup publishes the complete selection. Live changes share one
//! same-session setup so that concurrent changes never replace each other.
use crate::{InstructionSourceKind, ProjectInstructions};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Initialization {
    Current,
    WhenIdle,
    BeforeInput,
}

pub struct ExecutionConfiguration<'a> {
    pub instructions: &'a ProjectInstructions,
    pub tools: &'a [u8],
}

impl std::fmt::Debug for ExecutionConfiguration<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ExecutionConfiguration([REDACTED])")
    }
}

enum Initializer {
    SessionInstructions,
    OwnerPrompt,
    ToolCatalog,
}

impl Initializer {
    const ALL: [Self; 3] = [
        Self::SessionInstructions,
        Self::OwnerPrompt,
        Self::ToolCatalog,
    ];

    fn plan(
        &self,
        applied: &ExecutionConfiguration<'_>,
        desired: &ExecutionConfiguration<'_>,
    ) -> Initialization {
        use Initialization::{BeforeInput, Current, WhenIdle};
        match self {
            Self::SessionInstructions => {
                let required = |source: &&crate::InstructionSource| {
                    source.kind != InstructionSourceKind::Owner
                };
                if applied
                    .instructions
                    .sources
                    .iter()
                    .filter(required)
                    .ne(desired.instructions.sources.iter().filter(required))
                {
                    return BeforeInput;
                }
            }
            Self::OwnerPrompt => {
                if applied.instructions != desired.instructions {
                    return WhenIdle;
                }
            }
            Self::ToolCatalog if applied.tools != desired.tools => return BeforeInput,
            Self::ToolCatalog => {}
        }
        Current
    }
}

impl ExecutionConfiguration<'_> {
    pub fn initialization_for(&self, desired: &Self) -> Initialization {
        Initializer::ALL
            .iter()
            .map(|item| item.plan(self, desired))
            .max()
            .unwrap_or(Initialization::Current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InstructionSource, InvalidProjectInstructions};

    #[test]
    fn only_owner_changes_can_wait_for_idle() -> Result<(), InvalidProjectInstructions> {
        let instructions = |owner: &str, product: &str| {
            ProjectInstructions::new(vec![
                InstructionSource {
                    kind: InstructionSourceKind::Product,
                    text: product.into(),
                },
                InstructionSource {
                    kind: InstructionSourceKind::Owner,
                    text: owner.into(),
                },
            ])
        };
        let original = instructions("initial", "product")?;
        let applied = ExecutionConfiguration {
            instructions: &original,
            tools: b"tools",
        };
        assert_eq!(
            applied.initialization_for(&applied),
            Initialization::Current
        );
        for owner in ["new", ""] {
            let changed = instructions(owner, "product")?;
            let desired = ExecutionConfiguration {
                instructions: &changed,
                tools: b"tools",
            };
            assert_eq!(
                applied.initialization_for(&desired),
                Initialization::WhenIdle
            );
            assert_eq!(
                applied.initialization_for(&ExecutionConfiguration {
                    tools: b"changed",
                    ..desired
                }),
                Initialization::BeforeInput
            );
            assert_eq!(
                applied.initialization_for(&ExecutionConfiguration {
                    instructions: &instructions(owner, "changed")?,
                    ..desired
                }),
                Initialization::BeforeInput
            );
        }
        Ok(())
    }
}
