/// A question constructor shared by the Cargo API and the JavaScript binding.
#[derive(Clone, Copy)]
pub enum QuestionKind {
    Choice,
    Score,
    Boolean,
}

impl QuestionKind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "choice" => Some(Self::Choice),
            "score" => Some(Self::Score),
            "boolean" => Some(Self::Boolean),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Choice => "choice",
            Self::Score => "score",
            Self::Boolean => "boolean",
        }
    }

    pub fn fields<V>(
        self,
        label: impl FnOnce(&str) -> V,
        [instructions, detail]: [V; 2],
        detail_supplied: bool,
    ) -> Vec<(&'static str, V)> {
        let mut fields = vec![("type", label(self.name())), ("instructions", instructions)];
        match self {
            Self::Choice => fields.push(("options", detail)),
            Self::Score => fields.push(("levels", detail)),
            Self::Boolean if detail_supplied => fields.push(("criteria", detail)),
            Self::Boolean => {}
        }
        fields
    }
}
