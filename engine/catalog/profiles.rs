use super::*;
use crate::linear::{approximate, decimal, scalar, Q};
use num_traits::One;
use serde::de::IgnoredAny;

fn names<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    struct Keys;
    impl<'de> Visitor<'de> for Keys {
        type Value = Vec<String>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("named prototype map")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut names = Vec::new();
            while let Some(name) = map.next_key()? {
                names.push(name);
                map.next_value::<IgnoredAny>()?;
            }
            Ok(names)
        }
    }
    d.deserialize_map(Keys)
}

// Ties in surface and machine selection follow prototype order.
#[derive(Deserialize)]
struct Order {
    #[serde(deserialize_with = "names")]
    surfaces: Vec<String>,
    #[serde(deserialize_with = "names")]
    machines: Vec<String>,
}

pub(super) fn source(game: &str) -> &'static str {
    if game == "base" {
        include_str!("../../fbg/resources/base.json")
    } else {
        include_str!("../../fbg/resources/rules.json")
    }
}

pub(super) fn load(game: &str) -> Catalog {
    let text = source(game);
    let order: Order = serde_json::from_str(text).expect("embedded prototype order");
    let mut rules: Catalog = serde_json::from_str(text).expect("embedded game profile");
    rules.site_order = order.surfaces;
    rules.machine_order = order.machines;
    rules
}

impl Recipe {
    pub fn random(&self) -> bool {
        self.independent_probability.is_some()
            || self.shared_probability.is_some()
            || self.extra_count_fraction.is_some()
    }

    pub fn chance(&self, item: &str) -> Q {
        if let Some(range) = self.shared_probability.as_ref().and_then(|m| m.get(item)) {
            return approximate(&(decimal(range.max) - decimal(range.min)));
        }
        self.independent_probability
            .as_ref()
            .and_then(|m| m.get(item))
            .map_or_else(Q::one, |&n| approximate(&decimal(n)))
    }

    pub fn output(&self, item: &str, gross: f64, factor: &Q) -> Q {
        let exempt = self
            .ignored_by_productivity
            .get(item)
            .copied()
            .map(decimal)
            .unwrap_or_default();
        let extra = self
            .extra_count_fraction
            .as_ref()
            .and_then(|p| p.get(item))
            .and_then(Value::as_f64)
            .unwrap_or_default();
        let actual = (decimal(gross) + approximate(&decimal(extra)) - &exempt) * factor + exempt;
        if self.random() {
            actual * self.chance(item)
        } else {
            actual
        }
    }
}

impl Catalog {
    pub fn options(&self, r: &Recipe, site: Option<&str>) -> Vec<&str> {
        let properties = site.map(|s| &self.surfaces[s]);
        self.machine_order
            .iter()
            .filter(|&name| {
                let machine = &self.machines[name];
                properties.is_none_or(|p| permits(&machine.surface_conditions, p))
                    && machine
                        .categories
                        .iter()
                        .any(|cat| r.categories.contains(cat))
            })
            .map(String::as_str)
            .collect()
    }
    pub fn exclusion(
        &self,
        r: &Recipe,
        site: Option<&str>,
        expected: bool,
        options: &[&str],
    ) -> Vec<String> {
        self.exclusion_with_recovery(r, site, expected, options, false)
    }
    pub(crate) fn exclusion_with_recovery(
        &self,
        r: &Recipe,
        site: Option<&str>,
        expected: bool,
        options: &[&str],
        recovery: bool,
    ) -> Vec<String> {
        let mut reasons = Vec::new();
        if r.parameter || r.outputs.is_empty() {
            reasons.push("placeholder".to_owned());
        }
        if r.hidden && !recovery {
            reasons.push("hidden".to_owned());
        }
        if r.random() && !expected {
            reasons.push("random output".to_owned());
        }
        if r.probability.is_some() || (r.extra_count_fraction.is_some() && !recovery) {
            reasons.push("unsupported probability model".to_owned());
        }
        if let Some(s) = site.filter(|&s| !permits(&r.surface_conditions, &self.surfaces[s])) {
            reasons.push(format!("surface conditions on {s}"));
        }
        if options.is_empty() {
            reasons.push("no supported machine".to_owned());
        }
        reasons
    }
    pub fn preferred<'a>(&self, choices: &[&'a str]) -> Option<&'a str> {
        choices.iter().rev().copied().max_by(|a, b| {
            let a = &self.machines[*a];
            let b = &self.machines[*b];
            a.burner
                .is_none()
                .cmp(&b.burner.is_none())
                .then(a.prod.total_cmp(&b.prod))
                .then(a.slots.cmp(&b.slots))
                .then(a.speed.total_cmp(&b.speed))
                .then(b.size.cmp(&a.size))
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Query {
    game: String,
    surface: String,
    expected: bool,
    all: bool,
    query: Option<String>,
    produces: Option<String>,
    uses: Option<String>,
}

/// Query the original prototypes, annotating each record with eligible machines.
pub fn recipes(config: &str) -> Result<String, String> {
    let mut request: Query =
        serde_json::from_str(config).map_err(|e| format!("配方查询格式错误 {e}"))?;
    if request.game.is_empty() {
        request.game = "space-age".into();
    }
    if request.surface.is_empty() {
        request.surface = "nauvis".into();
    }
    let db = profile(&request.game)?;
    let site = (request.surface != "auto").then_some(request.surface.as_str());
    if site.is_some_and(|s| !db.surfaces.contains_key(s)) {
        return Err(format!("未知地表 {}", request.surface));
    }
    let mut raw: Value =
        serde_json::from_str(source(&request.game)).expect("embedded game profile");
    let mut output = Map::<Value>::new();
    let mut eligible = 0;
    for (name, r) in &db.recipes {
        let mut machines = db.options(r, site);
        let mut excluded = db.exclusion(r, site, request.expected, &machines);
        let mut sites = BTreeMap::new();
        if site.is_none() && excluded.is_empty() {
            for world in &db.site_order {
                let options = db.options(r, Some(world));
                if db
                    .exclusion(r, Some(world), request.expected, &options)
                    .is_empty()
                {
                    sites.insert(world, options);
                }
            }
            if sites.is_empty() {
                excluded.push("no common surface for the recipe and a supported machine".into());
            }
        }
        let available = excluded.is_empty();
        eligible += usize::from(available);
        if request.query.as_ref().is_some_and(|q| !name.contains(q))
            || request
                .produces
                .as_ref()
                .is_some_and(|item| !r.outputs.iter().any(|(k, _)| k == item))
            || request
                .uses
                .as_ref()
                .is_some_and(|item| !r.inputs.iter().any(|(k, _)| k == item))
            || !(available
                || request.all
                || request.query.is_some()
                || request.uses.is_some()
                || request.produces.is_some())
        {
            continue;
        }
        let mut row = raw["recipes"][name].take();
        if site.is_none() {
            machines = sites
                .values()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            row["sites"] = json!(sites);
        }
        row["machines"] = json!(machines);
        row["excluded"] = json!(excluded);
        if request.expected && r.random() {
            row["mean_outputs"] = json!(r
                .outputs
                .iter()
                .map(|(item, n)| (item.clone(), scalar(&(decimal(*n) * r.chance(item)))))
                .collect::<Rates>());
        }
        output.insert(name.clone(), row);
    }
    if output.is_empty() {
        return Err(format!("{} 中没有匹配的配方", request.game));
    }
    Ok(
        json!({"game":request.game,"version":db.version,"surface":request.surface,
             "conditions":site.and_then(|s|db.surfaces.get(s)),"total":db.recipes.len(),
             "eligible":eligible,"matches":output.len(),"recipes":output})
        .to_string(),
    )
}
