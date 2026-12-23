use super::{Initializer, policy};
use crate::js_glue::{Js, JsResult};
use serde_json::{Value, json};

impl<J: Js> Initializer<J> {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn skill_catalog(&self) -> JsResult<J> {
        let session = &self.session;
        let js = session.js;
        let sources = session.hook("sessionSkillSources", &[self.definition.clone(), self.options.clone()])?;
        let mut catalog = js.undefined();
        policy(js, "sessionSkills", &Value::Null, |effect, keys| match effect {
            "sourceCount" => {
                let has_sources = js
                    .numeric(&js.get_static(&sources, "length")?)
                    .is_some_and(|count| count > 0.0);
                Ok(json!(u32::from(has_sources)))
            }
            "allowedCount" => {
                let ids = js.get_static(&self.definition, "skillIds")?;
                let count = js
                    .numeric(&js.opt_get_static(&ids, "length")?)
                    .map(|value| u32::from(value > 0.0));
                Ok(json!(count))
            }
            "build" => {
                let fields = js.parse(js.string(&keys.to_string()))?;
                catalog = session.hook(
                    "createSessionSkillCatalog",
                    &[sources.clone(), self.definition.clone(), self.options.clone(), fields],
                )?;
                Ok(Value::Null)
            }
            _ => Err(js.error("TypeError", "Unknown session skill catalog effect")),
        })?;
        Ok(catalog)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(super) fn tool_catalog(&self) -> JsResult<J> {
        let session = &self.session;
        let js = session.js;
        let mut skill_tools = js.undefined();
        let mut team_tools = js.array(&[])?;
        let mut catalog = js.undefined();
        policy(js, "sessionCatalog", &Value::Null, |effect, access| {
            match effect {
                "skillTools" => skill_tools = self.skill_tools()?,
                "teamAccess" => {
                    let mode = js.opt_get_static(&self.option("team")?, "tools")?;
                    return Ok(json!(js.text(&mode)));
                }
                "teamEnabled" => {
                    let mode = js.opt_get_static(&self.option("team")?, "tools")?;
                    return Ok(json!(!js.equal(&mode, &js.boolean(false))));
                }
                "teamTools" => team_tools = self.team_tools(access.as_str().unwrap_or_default())?,
                "catalog" => {
                    catalog = session.hook(
                        "createSessionToolCatalog",
                        &[
                            js.get_static(&self.definition, "tools")?,
                            self.option("tools")?,
                            skill_tools.clone(),
                            team_tools.clone(),
                        ],
                    )?;
                }
                _ => return Err(js.error("TypeError", "Unknown session tool catalog effect")),
            }
            Ok(Value::Null)
        })?;
        Ok(catalog)
    }

    fn skill_tools(&self) -> JsResult<J> {
        let session = &self.session;
        let js = session.js;
        let skills = session.get("skillCatalog")?;
        if js.is_undefined(&skills) {
            return js.array(&[]);
        }
        let options = js.get_static(&self.definition, "skillOptions")?;
        session.hook(
            "createSkillTools",
            &[skills, options, session.bind("skillLookup", &[])?],
        )
    }

    fn team_tools(&self, access: &str) -> JsResult<J> {
        let js = self.session.js;
        let team = self.option("team")?;
        if js.nullish(&team) {
            return js.array(&[]);
        }
        let receiver = js.get_static(&team, "team")?;
        let method = js.get_static(&receiver, "toolsFor")?;
        let name = js.get_static(&self.option("team")?, "name")?;
        let name = if js.nullish(&name) {
            js.get_static(&self.definition, "id")?
        } else {
            name
        };
        let result = js.invoke(&method, &receiver, &[name, js.string(access)])?;
        if js.nullish(&result) { js.array(&[]) } else { Ok(result) }
    }
}
