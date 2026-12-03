use ai_agent_sdk_core::skills;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct SkillCatalogAdmission {
    inner: skills::SkillCatalogAdmission,
}

#[wasm_bindgen]
impl SkillCatalogAdmission {
    #[wasm_bindgen(constructor)]
    pub fn new(max_skills: f64, max_bytes: f64, strict: bool) -> Self {
        Self {
            inner: skills::SkillCatalogAdmission::new(max_skills, max_bytes, strict),
        }
    }

    pub fn preflight(&self, id: u32, allowed: bool, candidate: bool) -> u32 {
        self.inner.preflight(id, allowed, candidate) as u32
    }

    pub fn commit(&mut self, id: u32, bytes: f64, candidate: bool) -> u32 {
        self.inner.commit(id, bytes, candidate) as u32
    }

    #[wasm_bindgen(getter)]
    pub fn strict(&self) -> bool {
        self.inner.strict()
    }
}
