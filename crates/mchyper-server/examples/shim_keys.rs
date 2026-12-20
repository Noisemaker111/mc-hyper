//! Lists every hand-written shim the session loader registers, grouped by
//! owner class, so shim-deletion work can be planned and checked.
//!
//!   cargo run --profile iterate -p mchyper-server --example shim_keys -- [PREFIX]
//!
//! Prints `count owner` sorted by count, then a total. With PREFIX (an
//! internal-name prefix such as `org/slf4j/` or `net/minecraft/nbt/`) it
//! also prints each matching `owner.name descriptor`.
use std::collections::BTreeMap;

use mchyper_jvmrt::classloader::ModClassLoader;
use mchyper_jvmrt::mod_shims::register_default_mod_shims;

fn main() {
    let prefix = std::env::args().nth(1);
    let mut loader = ModClassLoader::new();
    register_default_mod_shims(&mut loader);
    let methods = loader.registered_shim_keys();
    let fields: Vec<_> = loader.registered_static_field_keys().collect();
    let mut by_owner: BTreeMap<&str, usize> = BTreeMap::new();
    for (owner, _, _) in methods.iter().chain(fields.iter()) {
        *by_owner.entry(owner.as_str()).or_default() += 1;
    }
    let mut ranked: Vec<_> = by_owner.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (owner, count) in &ranked {
        if prefix.as_deref().is_none_or(|p| owner.starts_with(p)) {
            println!("{count:>5} {owner}");
        }
    }
    if let Some(prefix) = &prefix {
        let matching: Vec<_> = methods.iter().filter(|(owner, _, _)| owner.starts_with(prefix.as_str())).collect();
        for (owner, name, descriptor) in &matching {
            println!("method {owner}.{name} {descriptor}");
        }
        for (owner, name, descriptor) in fields.iter().filter(|(owner, _, _)| owner.starts_with(prefix.as_str())) {
            println!("static {owner}.{name} {descriptor}");
        }
        println!("{} method shims and {} static field shims under {prefix}", matching.len(), fields.iter().filter(|(o, _, _)| o.starts_with(prefix.as_str())).count());
    }
    println!("{} method shims, {} static field shims, {} owners", methods.len(), fields.len(), ranked.len());
}
