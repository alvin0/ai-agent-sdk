use ai_agent_sdk_core::skills;
use napi_derive::napi;

#[napi]
pub struct SkillCatalogAdmission {
    inner: skills::SkillCatalogAdmission,
}

#[napi]
impl SkillCatalogAdmission {
    #[napi(constructor)]
    pub fn new(max_skills: f64, max_bytes: f64, strict: bool) -> Self {
        Self {
            inner: skills::SkillCatalogAdmission::new(max_skills, max_bytes, strict),
        }
    }

    #[napi]
    pub fn preflight(&self, id: u32, allowed: bool, candidate: bool) -> u32 {
        self.inner.preflight(id, allowed, candidate) as u32
    }

    #[napi]
    pub fn commit(&mut self, id: u32, bytes: f64, candidate: bool) -> u32 {
        self.inner.commit(id, bytes, candidate) as u32
    }

    #[napi(getter)]
    pub fn strict(&self) -> bool {
        self.inner.strict()
    }
}
