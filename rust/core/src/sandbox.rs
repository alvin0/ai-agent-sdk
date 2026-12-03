use std::{collections::HashMap, fmt};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidSandboxFacts;

impl fmt::Display for InvalidSandboxFacts {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid sandbox policy facts")
    }
}

impl std::error::Error for InvalidSandboxFacts {}

/// Select the narrower rank while preserving the host's handling of unknown ranks.
pub fn narrow_authority(ceiling: f64, requested: f64) -> bool {
    requested < ceiling
}

/// The first exceeded limit in wall-clock, process, memory, CPU order.
pub fn resource_breach<E>(mut exceeded: impl FnMut(u32) -> Result<bool, E>) -> Result<u32, E> {
    for index in 0..4 {
        if exceeded(index)? {
            return Ok(index + 1);
        }
    }
    Ok(0)
}

const WRITE: u32 = 2;
const RESTRICTION: u32 = 3;

#[derive(Clone, Copy)]
struct Layer {
    path: usize,
    access: u32,
    origin: u32,
}

struct PathFacts<'a> {
    boundary: usize,
    depth: u32,
    lexical: u32,
    key: &'a [u16],
}

struct GrantFacts<'a> {
    paths: Vec<PathFacts<'a>>,
    standing: Vec<Layer>,
    restrictions: Vec<Layer>,
    approvals: Vec<Layer>,
}

type GrantResult<T> = Result<T, InvalidSandboxFacts>;

impl<'a> GrantFacts<'a> {
    fn read(words: &[u32], units: &'a [u16]) -> GrantResult<Self> {
        let [paths, standing, restrictions, approvals, body @ ..] = words else {
            return Err(InvalidSandboxFacts);
        };
        let paths = *paths as usize;
        let standing = *standing as usize;
        let restrictions = *restrictions as usize;
        let approvals = *approvals as usize;
        let path_words = paths.checked_mul(4).ok_or(InvalidSandboxFacts)?;
        let (path_words, layers) = body.split_at_checked(path_words).ok_or(InvalidSandboxFacts)?;
        let expected_layers = standing
            .checked_add(restrictions)
            .and_then(|count| count.checked_add(approvals))
            .ok_or(InvalidSandboxFacts)?;
        let (layers, remainder) = layers.as_chunks::<3>();
        if !remainder.is_empty() || layers.len() != expected_layers {
            return Err(InvalidSandboxFacts);
        }

        let mut tail = units;
        let mut path_facts = Vec::with_capacity(paths);
        for &[boundary, depth, lexical, length] in path_words.as_chunks::<4>().0 {
            let (key, next) = tail.split_at_checked(length as usize).ok_or(InvalidSandboxFacts)?;
            if boundary as usize >= paths {
                return Err(InvalidSandboxFacts);
            }
            path_facts.push(PathFacts {
                boundary: boundary as usize,
                depth,
                lexical,
                key,
            });
            tail = next;
        }
        if !tail.is_empty() {
            return Err(InvalidSandboxFacts);
        }

        let entries = layers
            .iter()
            .map(|&[path, access, origin]| {
                if path as usize >= paths || access > WRITE || origin > 4 {
                    return Err(InvalidSandboxFacts);
                }
                Ok(Layer {
                    path: path as usize,
                    access,
                    origin,
                })
            })
            .collect::<GrantResult<Vec<_>>>()?;
        let (standing, rest) = entries.split_at_checked(standing).ok_or(InvalidSandboxFacts)?;
        let (restrictions, approvals) = rest.split_at_checked(restrictions).ok_or(InvalidSandboxFacts)?;
        Ok(Self {
            paths: path_facts,
            standing: standing.to_vec(),
            restrictions: restrictions.to_vec(),
            approvals: approvals.to_vec(),
        })
    }
}

struct PathRelations {
    key_ids: Vec<usize>,
    ancestors: Vec<Vec<usize>>,
}

impl PathRelations {
    fn new(paths: &[PathFacts<'_>]) -> GrantResult<Self> {
        let keys: HashMap<_, _> = paths.iter().enumerate().map(|(id, path)| (path.key, id)).collect();
        let key_ids = paths
            .iter()
            .map(|path| keys.get(path.key).copied().ok_or(InvalidSandboxFacts))
            .collect::<GrantResult<Vec<_>>>()?;
        let ancestors = paths
            .iter()
            .zip(&key_ids)
            .map(|(path, &key_id)| {
                let mut matches = Vec::new();
                for (index, _) in path
                    .key
                    .iter()
                    .enumerate()
                    .filter(|(_, unit)| **unit == u16::from(b'/'))
                {
                    matches.extend(path.key.get(..index).and_then(|prefix| keys.get(prefix)));
                    matches.extend(path.key.get(..=index).and_then(|prefix| keys.get(prefix)));
                }
                matches.push(key_id);
                matches
            })
            .collect();
        Ok(Self { key_ids, ancestors })
    }
}

struct EffectiveAccess<'a> {
    baseline: u32,
    relations: &'a PathRelations,
    seen: Vec<Option<(usize, u32)>>,
    revision: usize,
}

impl<'a> EffectiveAccess<'a> {
    fn new(baseline: u32, relations: &'a PathRelations) -> Self {
        Self {
            baseline,
            relations,
            seen: vec![None; relations.key_ids.len()],
            revision: 0,
        }
    }
    fn apply(&mut self, layer: Layer) -> GrantResult<()> {
        let &key = self.relations.key_ids.get(layer.path).ok_or(InvalidSandboxFacts)?;
        let slot = self.seen.get_mut(key).ok_or(InvalidSandboxFacts)?;
        self.revision += 1;
        *slot = Some((self.revision, layer.access));
        Ok(())
    }
    fn at(&self, path: usize) -> u32 {
        self.relations
            .ancestors
            .get(path)
            .into_iter()
            .flatten()
            .filter_map(|&id| self.seen.get(id).copied().flatten())
            .max_by_key(|&(revision, _)| revision)
            .map_or(self.baseline, |(_, access)| access)
    }
}

struct GrantPlanner<'a> {
    paths: Vec<PathFacts<'a>>,
    relations: PathRelations,
    baseline: u32,
}

impl GrantPlanner<'_> {
    fn collapse(&self, mut layers: Vec<Layer>) -> GrantResult<Vec<Layer>> {
        layers.sort_by_key(|layer| {
            self.paths
                .get(layer.path)
                .map(|path| (path.depth, layer.origin, path.lexical))
        });
        let mut last_at = vec![0; self.paths.len()];
        for (index, layer) in layers.iter().enumerate() {
            *last_at.get_mut(layer.path).ok_or(InvalidSandboxFacts)? = index;
        }
        let mut effective = EffectiveAccess::new(self.baseline, &self.relations);
        let mut kept = Vec::new();
        for (position, layer) in layers.into_iter().enumerate() {
            if last_at.get(layer.path) == Some(&position) && effective.at(layer.path) != layer.access {
                effective.apply(layer)?;
                kept.push(layer);
            }
        }
        Ok(kept)
    }

    fn intersect(&self, standing: Vec<Layer>, restrictions: Vec<Layer>) -> GrantResult<Vec<Layer>> {
        if restrictions.is_empty() {
            return Ok(standing);
        }
        let paths = &self.paths;
        let path_order = |id: usize| paths.get(id).map(|path| (path.depth, path.lexical));
        let mut standing_access = EffectiveAccess::new(self.baseline, &self.relations);
        let mut restriction_access = EffectiveAccess::new(WRITE, &self.relations);
        let mut effective = EffectiveAccess::new(self.baseline, &self.relations);

        let mut boundaries = Vec::with_capacity(standing.len() + restrictions.len());
        for layer in standing {
            standing_access.apply(layer)?;
            boundaries.push(paths.get(layer.path).ok_or(InvalidSandboxFacts)?.boundary);
        }
        let mut restrictions = restrictions;
        for layer in &mut restrictions {
            layer.path = paths.get(layer.path).ok_or(InvalidSandboxFacts)?.boundary;
            boundaries.push(layer.path);
        }
        restrictions.sort_by_key(|layer| path_order(layer.path));
        for layer in restrictions {
            restriction_access.apply(layer)?;
        }

        boundaries.sort_by_key(|&path| path_order(path));
        let mut visited = vec![false; paths.len()];
        let mut layers = Vec::new();
        for path in boundaries {
            let visit = visited.get_mut(path).ok_or(InvalidSandboxFacts)?;
            if std::mem::replace(visit, true) {
                continue;
            }
            let access = standing_access.at(path).min(restriction_access.at(path));
            if effective.at(path) != access {
                let layer = Layer {
                    path,
                    access,
                    origin: RESTRICTION,
                };
                effective.apply(layer)?;
                layers.push(layer);
            }
        }
        Ok(layers)
    }
}

/// Resolve layered filesystem grants. The host supplies JavaScript path identity,
/// depth, locale ordering and case-folded UTF-16 keys. The four header words give
/// path, standing, restriction and approval counts. Path records are
/// [normalized boundary id, depth, lexical position, comparison key length].
/// Layers are [path id, access, origin], both in the input and output.
pub fn grant_plan(words: &[u32], compare_units: &[u16], baseline: f64) -> GrantResult<Vec<u32>> {
    let baseline = match baseline {
        0.0 => 0,
        1.0 => 1,
        2.0 => 2,
        _ => return Err(InvalidSandboxFacts),
    };
    let GrantFacts {
        paths,
        standing,
        restrictions,
        approvals,
    } = GrantFacts::read(words, compare_units)?;
    let relations = PathRelations::new(&paths)?;
    let planner = GrantPlanner {
        paths,
        relations,
        baseline,
    };
    let standing = planner.collapse(standing)?;
    let mut layers = planner.intersect(standing, restrictions)?;
    layers.extend(approvals);
    let layers = planner.collapse(layers)?;
    let mut output = Vec::with_capacity(layers.len() * 3);
    for Layer { path, access, origin } in layers {
        output.extend([u32::try_from(path).map_err(|_| InvalidSandboxFacts)?, access, origin]);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::{InvalidSandboxFacts, grant_plan, narrow_authority, resource_breach};

    #[test]
    fn intersects_standing_grants_and_reopens_an_approved_descendant() -> Result<(), Box<dyn std::error::Error>> {
        let paths = ["/r", "/r/private", "/r/private/x", "/r/private/x/review"];
        let mut words = vec![4, 3, 1, 1];
        for (index, path) in (0..).zip(paths) {
            words.extend([index, index + 1, index, u32::try_from(path.len())?]);
        }
        words.extend([0, 2, 0, 1, 1, 2, 2, 2, 2, 1, 0, 3, 3, 2, 4]);
        let units: Vec<_> = paths.into_iter().flat_map(str::encode_utf16).collect();
        assert_eq!(grant_plan(&words, &units, 0.0), Ok(vec![0, 2, 3, 1, 0, 3, 3, 2, 4]));
        assert_eq!(
            grant_plan(&words, units.get(1..).ok_or(InvalidSandboxFacts)?, 0.0),
            Err(InvalidSandboxFacts)
        );
        assert_eq!(
            grant_plan(&[0, u32::MAX, u32::MAX, 2], &[], 0.0),
            Err(InvalidSandboxFacts)
        );
        Ok(())
    }

    #[test]
    fn authority_and_breach_priorities_do_not_eagerly_request_facts() {
        assert!(narrow_authority(2.0, 0.0));
        assert!(!narrow_authority(0.0, 2.0));
        let mut seen = Vec::new();
        let decision = resource_breach(|fact| {
            seen.push(fact);
            if fact == 3 {
                Err("unexpected read")
            } else {
                Ok(fact == 2)
            }
        });
        assert_eq!(decision, Ok(3));
        assert_eq!(seen, [0, 1, 2]);
    }
}
