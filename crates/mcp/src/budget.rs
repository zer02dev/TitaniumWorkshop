//! Podsumowanie budżetu według tych samych zasad co w aplikacji
//! (`ui/src/lib/budget.ts` i `parts.ts`).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use titanium_core::Object;

const CATEGORIES: [&str; 6] = ["uslugi", "narzedzia", "chemia", "eksploatacja", "transport", "oplaty"];

#[derive(Default)]
pub struct Totals {
    parts: f64,
    expenses: f64,
    to_buy: f64,
    without_price: usize,
    categories: BTreeMap<String, f64>,
}

impl Totals {
    pub fn add_part(&mut self, part: &Object) {
        let status = part.meta.status.as_deref().unwrap_or_default();
        if matches!(status, "zwrot" | "do-sprzedazy" | "zdemontowana") {
            return;
        }
        let Some(price) = number(part, "price") else {
            self.without_price += 1;
            return;
        };
        let total = price * number(part, "quantity").filter(|q| *q > 0.0).unwrap_or(1.0);
        if matches!(status, "zamowiona" | "dostarczona" | "zamontowana") {
            self.parts += total;
            *self.categories.entry("czesci".into()).or_default() += total;
        } else {
            self.to_buy += total;
        }
    }

    pub fn add_expense(&mut self, expense: &Object) {
        let Some(amount) = number(expense, "amount") else { return };
        self.expenses += amount;
        let category = expense.meta.extra.get("category").and_then(|v| v.as_str());
        let category = category.filter(|c| CATEGORIES.contains(c)).unwrap_or("inne");
        *self.categories.entry(category.into()).or_default() += amount;
    }

    pub fn summary(&self, limit: Option<(f64, String)>) -> Value {
        let spent = self.parts + self.expenses;
        let categories: BTreeMap<_, _> = self.categories.iter().map(|(k, v)| (k, round(*v))).collect();
        let mut out = json!({
            "spent": round(spent),
            "parts_spent": round(self.parts),
            "expenses": round(self.expenses),
            "parts_to_buy": round(self.to_buy),
            "forecast": round(spent + self.to_buy),
            "by_category": categories,
            "parts_without_price": self.without_price,
        });
        if let Some((limit, path)) = limit {
            out["limit"] = json!({
                "value": round(limit),
                "path": path,
                "left": round(limit - spent),
                "left_after_planned_parts": round(limit - spent - self.to_buy),
            });
        }
        out
    }
}

/// Limit z aktywnego założenia (`budget` większe od zera).
pub fn limit(assumption: &Object) -> Option<f64> {
    let active = assumption.meta.status.as_deref().is_none_or(|s| s.is_empty() || s == "aktywne");
    number(assumption, "budget").filter(|v| active && *v > 0.0)
}

/// Liczba albo tekst w rodzaju `1 200,50`.
fn number(obj: &Object, key: &str) -> Option<f64> {
    let value = obj.meta.extra.get(key)?;
    let number = match value.as_str() {
        Some(text) => {
            let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            text.replacen(',', ".", 1).parse().ok()?
        }
        None => value.as_f64()?,
    };
    number.is_finite().then_some(number)
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}
