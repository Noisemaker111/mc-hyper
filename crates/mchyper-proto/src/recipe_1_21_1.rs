//! Exact Vanilla Minecraft 1.21.1 (protocol 767) / NeoForge 21.1.267
//! `ClientboundUpdateRecipesPacket` (Play S2C `0x77`) and
//! `RecipeHolder.STREAM_CODEC` wire codecs.
//!
//! Decoding is strictly fail-closed: negative counts/IDs, invalid
//! resource locations, unknown serializer IDs, out-of-range categories,
//! shaped dimensions outside `1..=3`, bad booleans, non-finite experience
//! values, non-zero data-component patch counts, truncation, and trailing
//! bytes all return [`ProtoError`] rather than clamping or panicking.

use crate::ProtoError;
use crate::codec::{WireReader, WireWriter};
use crate::packets::Packet;

/// Play S2C packet ID for `minecraft:update_recipes` in 1.21.1.
pub const UPDATE_RECIPES_PACKET_ID: i32 = 0x77;

/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:crafting_shaped`.
pub const SERIALIZER_CRAFTING_SHAPED: i32 = 0;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:crafting_shapeless`.
pub const SERIALIZER_CRAFTING_SHAPELESS: i32 = 1;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:smelting`.
pub const SERIALIZER_SMELTING: i32 = 15;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:blasting`.
pub const SERIALIZER_BLASTING: i32 = 16;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:smoking`.
pub const SERIALIZER_SMOKING: i32 = 17;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:campfire_cooking`.
pub const SERIALIZER_CAMPFIRE_COOKING: i32 = 18;
/// `BuiltInRegistries.RECIPE_SERIALIZER` ID: `minecraft:stonecutting`.
pub const SERIALIZER_STONECUTTING: i32 = 19;

/// `CraftingBookCategory` ordinal: Building.
pub const CRAFTING_CATEGORY_BUILDING: i32 = 0;
/// `CraftingBookCategory` ordinal: Redstone.
pub const CRAFTING_CATEGORY_REDSTONE: i32 = 1;
/// `CraftingBookCategory` ordinal: Equipment.
pub const CRAFTING_CATEGORY_EQUIPMENT: i32 = 2;
/// `CraftingBookCategory` ordinal: Misc.
pub const CRAFTING_CATEGORY_MISC: i32 = 3;

/// `CookingBookCategory` ordinal: Food.
pub const COOKING_CATEGORY_FOOD: i32 = 0;
/// `CookingBookCategory` ordinal: Blocks.
pub const COOKING_CATEGORY_BLOCKS: i32 = 1;
/// `CookingBookCategory` ordinal: Misc.
pub const COOKING_CATEGORY_MISC: i32 = 2;

/// One `ItemStack` on the 1.21.1 recipe wire.
///
/// A count of `0` is the empty stack and carries no further bytes; in that
/// case `item_id` is `0` and ignored on encode. A positive count carries
/// `item_id` plus an empty `DataComponentPatch` (zero added, zero removed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStack1211 {
    /// Stack count (`>= 0`; `0` means empty).
    pub count: i32,
    /// `minecraft:item` registry numeric ID (used only when `count > 0`).
    pub item_id: i32,
}

impl ItemStack1211 {
    /// Creates a non-empty item stack (`item_id`, `count > 0`).
    pub const fn new(item_id: i32, count: i32) -> Self {
        Self { count, item_id }
    }

    /// Creates the empty stack (count `0`, no item ID bytes on the wire).
    pub const fn empty() -> Self {
        Self {
            count: 0,
            item_id: 0,
        }
    }
}

/// `Ingredient` on the 1.21.1 recipe wire: a count-prefixed list of
/// `ItemStack`s. Vanilla and NeoForge 21.1.267 produce the same bytes for
/// simple (non-data-component) ingredients.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ingredient1211 {
    /// Accepted item stacks (`>= 0` entries).
    pub items: Vec<ItemStack1211>,
}

impl Ingredient1211 {
    /// The empty ingredient (used for empty shaped-recipe cells).
    pub fn empty() -> Self {
        Self { items: Vec::new() }
    }

    /// An ingredient accepting a single item stack of `count` 1.
    pub fn single(item_id: i32) -> Self {
        Self {
            items: vec![ItemStack1211::new(item_id, 1)],
        }
    }
}

/// `ShapedRecipe` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapedRecipe1211 {
    /// Recipe book group (may be empty).
    pub group: String,
    /// `CraftingBookCategory` ordinal (`0..=3`).
    pub category: i32,
    /// Pattern width (`1..=3`).
    pub width: i32,
    /// Pattern height (`1..=3`).
    pub height: i32,
    /// Exactly `width * height` ingredients in row-major order.
    pub ingredients: Vec<Ingredient1211>,
    /// Result stack.
    pub result: ItemStack1211,
    /// Whether to show the recipe toast/notification.
    pub show_notification: bool,
}

/// `ShapelessRecipe` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapelessRecipe1211 {
    /// Recipe book group (may be empty).
    pub group: String,
    /// `CraftingBookCategory` ordinal (`0..=3`).
    pub category: i32,
    /// Shapeless ingredients (`>= 0`).
    pub ingredients: Vec<Ingredient1211>,
    /// Result stack.
    pub result: ItemStack1211,
}

/// `SimpleCookingRecipe` payload shared by smelting, blasting, smoking,
/// and campfire cooking.
#[derive(Debug, Clone, PartialEq)]
pub struct SimpleCookingRecipe1211 {
    /// Recipe book group (may be empty).
    pub group: String,
    /// `CookingBookCategory` ordinal (`0..=2`).
    pub category: i32,
    /// Input ingredient.
    pub ingredient: Ingredient1211,
    /// Result stack.
    pub result: ItemStack1211,
    /// Cooking experience (finite `f32`).
    pub experience: f32,
    /// Cooking time in ticks (`>= 0`).
    pub cooking_time: i32,
}

/// `StonecutterRecipe` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StonecuttingRecipe1211 {
    /// Recipe book group (may be empty).
    pub group: String,
    /// Input ingredient.
    pub ingredient: Ingredient1211,
    /// Result stack.
    pub result: ItemStack1211,
}

/// One recipe body, tagged by the serializer variant that determines the
/// `BuiltInRegistries.RECIPE_SERIALIZER` VarInt on the wire.
#[derive(Debug, Clone, PartialEq)]
pub enum Recipe1211 {
    /// `minecraft:crafting_shaped` (serializer `0`).
    CraftingShaped(ShapedRecipe1211),
    /// `minecraft:crafting_shapeless` (serializer `1`).
    CraftingShapeless(ShapelessRecipe1211),
    /// `minecraft:smelting` (serializer `15`).
    Smelting(SimpleCookingRecipe1211),
    /// `minecraft:blasting` (serializer `16`).
    Blasting(SimpleCookingRecipe1211),
    /// `minecraft:smoking` (serializer `17`).
    Smoking(SimpleCookingRecipe1211),
    /// `minecraft:campfire_cooking` (serializer `18`).
    CampfireCooking(SimpleCookingRecipe1211),
    /// `minecraft:stonecutting` (serializer `19`).
    Stonecutting(StonecuttingRecipe1211),
}

impl Recipe1211 {
    /// The `BuiltInRegistries.RECIPE_SERIALIZER` numeric ID for this body.
    pub const fn serializer_id(&self) -> i32 {
        match self {
            Self::CraftingShaped(_) => SERIALIZER_CRAFTING_SHAPED,
            Self::CraftingShapeless(_) => SERIALIZER_CRAFTING_SHAPELESS,
            Self::Smelting(_) => SERIALIZER_SMELTING,
            Self::Blasting(_) => SERIALIZER_BLASTING,
            Self::Smoking(_) => SERIALIZER_SMOKING,
            Self::CampfireCooking(_) => SERIALIZER_CAMPFIRE_COOKING,
            Self::Stonecutting(_) => SERIALIZER_STONECUTTING,
        }
    }
}

/// One `RecipeHolder`: a resource-location ID plus its serializer body.
#[derive(Debug, Clone, PartialEq)]
pub struct RecipeHolder1211 {
    /// Recipe resource location (`ns:path`).
    pub id: String,
    /// Serializer body.
    pub recipe: Recipe1211,
}

/// Clientbound Update Recipes (Play S2C `0x77`): the full recipe table.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UpdateRecipes1211S2C {
    /// Recipe holders in deterministic wire order.
    pub recipes: Vec<RecipeHolder1211>,
}

impl Packet for UpdateRecipes1211S2C {
    const ID: i32 = UPDATE_RECIPES_PACKET_ID;

    fn encode(&self) -> Vec<u8> {
        let mut w = WireWriter::new();
        write_len(&mut w, self.recipes.len());
        for holder in &self.recipes {
            w.write_string(&holder.id);
            w.write_varint(holder.recipe.serializer_id());
            match &holder.recipe {
                Recipe1211::CraftingShaped(recipe) => write_shaped(&mut w, recipe),
                Recipe1211::CraftingShapeless(recipe) => write_shapeless(&mut w, recipe),
                Recipe1211::Smelting(recipe)
                | Recipe1211::Blasting(recipe)
                | Recipe1211::Smoking(recipe)
                | Recipe1211::CampfireCooking(recipe) => write_cooking(&mut w, recipe),
                Recipe1211::Stonecutting(recipe) => write_stonecutting(&mut w, recipe),
            }
        }
        w.into_bytes()
    }

    fn decode(bytes: &[u8]) -> Result<Self, ProtoError> {
        let mut r = WireReader::new(bytes);
        let recipe_count = read_bounded_count(&mut r)?;
        let mut recipes = Vec::with_capacity(recipe_count);
        for _ in 0..recipe_count {
            let id = read_resource_location(&mut r)?;
            let serializer_id = r.read_varint()?;
            let recipe = decode_recipe(&mut r, serializer_id)?;
            recipes.push(RecipeHolder1211 { id, recipe });
        }
        r.ensure_done()?;
        Ok(Self { recipes })
    }
}

fn write_len(w: &mut WireWriter, len: usize) {
    w.write_varint(i32::try_from(len).unwrap_or(i32::MAX));
}

fn write_item_stack(w: &mut WireWriter, stack: &ItemStack1211) {
    w.write_varint(stack.count);
    if stack.count > 0 {
        w.write_varint(stack.item_id);
        // DataComponentPatch: empty added and removed lists.
        w.write_varint(0);
        w.write_varint(0);
    }
}

fn write_ingredient(w: &mut WireWriter, ingredient: &Ingredient1211) {
    write_len(w, ingredient.items.len());
    for stack in &ingredient.items {
        write_item_stack(w, stack);
    }
}

fn write_shaped(w: &mut WireWriter, recipe: &ShapedRecipe1211) {
    w.write_string(&recipe.group);
    w.write_varint(recipe.category);
    w.write_varint(recipe.width);
    w.write_varint(recipe.height);
    for ingredient in &recipe.ingredients {
        write_ingredient(w, ingredient);
    }
    write_item_stack(w, &recipe.result);
    w.write_bool(recipe.show_notification);
}

fn write_shapeless(w: &mut WireWriter, recipe: &ShapelessRecipe1211) {
    w.write_string(&recipe.group);
    w.write_varint(recipe.category);
    write_len(w, recipe.ingredients.len());
    for ingredient in &recipe.ingredients {
        write_ingredient(w, ingredient);
    }
    write_item_stack(w, &recipe.result);
}

fn write_cooking(w: &mut WireWriter, recipe: &SimpleCookingRecipe1211) {
    w.write_string(&recipe.group);
    w.write_varint(recipe.category);
    write_ingredient(w, &recipe.ingredient);
    write_item_stack(w, &recipe.result);
    w.write_f32(recipe.experience);
    w.write_varint(recipe.cooking_time);
}

fn write_stonecutting(w: &mut WireWriter, recipe: &StonecuttingRecipe1211) {
    w.write_string(&recipe.group);
    write_ingredient(w, &recipe.ingredient);
    write_item_stack(w, &recipe.result);
}

fn read_bounded_count(r: &mut WireReader<'_>) -> Result<usize, ProtoError> {
    let count = r.read_varint()?;
    if count < 0 {
        return Err(ProtoError::InvalidData);
    }
    let count = count.cast_unsigned() as usize;
    // Every element needs at least one byte on the wire; this rejects
    // absurd counts before allocating.
    if count > r.remaining() {
        return Err(ProtoError::Truncated);
    }
    Ok(count)
}

fn read_in_range(r: &mut WireReader<'_>, min: i32, max: i32) -> Result<i32, ProtoError> {
    let value = r.read_varint()?;
    if value < min || value > max {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_non_negative(r: &mut WireReader<'_>) -> Result<i32, ProtoError> {
    let value = r.read_varint()?;
    if value < 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_finite_f32(r: &mut WireReader<'_>) -> Result<f32, ProtoError> {
    let value = r.read_f32()?;
    if !value.is_finite() {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

/// Whether `value` is a valid 1.21.1 `ResourceLocation` (`ns:path`): a
/// non-empty namespace, a single colon, and lowercase ASCII resource
/// characters on both sides. The path may be empty because
/// `ResourceLocation.isValidPath("")` is true in 1.21.1.
fn is_valid_resource_location(value: &str) -> bool {
    let Some((namespace, path)) = value.split_once(':') else {
        return false;
    };
    if namespace.is_empty() || path.contains(':') {
        return false;
    }
    let namespace_ok = namespace.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.')
    });
    let path_ok = path.bytes().all(|b| {
        b.is_ascii_lowercase()
            || b.is_ascii_digit()
            || matches!(b, b'_' | b'-' | b'.' | b'/')
    });
    namespace_ok && path_ok
}

fn read_resource_location(r: &mut WireReader<'_>) -> Result<String, ProtoError> {
    let value = r.read_string()?;
    if !is_valid_resource_location(&value) {
        return Err(ProtoError::InvalidData);
    }
    Ok(value)
}

fn read_item_stack(r: &mut WireReader<'_>) -> Result<ItemStack1211, ProtoError> {
    let count = r.read_varint()?;
    if count < 0 {
        return Err(ProtoError::InvalidData);
    }
    if count == 0 {
        return Ok(ItemStack1211::empty());
    }
    let item_id = r.read_varint()?;
    if item_id < 0 {
        return Err(ProtoError::InvalidData);
    }
    let added = r.read_varint()?;
    if added != 0 {
        return Err(ProtoError::InvalidData);
    }
    let removed = r.read_varint()?;
    if removed != 0 {
        return Err(ProtoError::InvalidData);
    }
    Ok(ItemStack1211 { count, item_id })
}

fn read_ingredient(r: &mut WireReader<'_>) -> Result<Ingredient1211, ProtoError> {
    let count = read_bounded_count(r)?;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        items.push(read_item_stack(r)?);
    }
    Ok(Ingredient1211 { items })
}

fn read_shaped_body(r: &mut WireReader<'_>) -> Result<ShapedRecipe1211, ProtoError> {
    let group = r.read_string()?;
    let category = read_in_range(r, 0, 3)?;
    let width = read_in_range(r, 1, 3)?;
    let height = read_in_range(r, 1, 3)?;
    let slot_count = (width * height) as usize;
    let mut ingredients = Vec::with_capacity(slot_count);
    for _ in 0..slot_count {
        ingredients.push(read_ingredient(r)?);
    }
    let result = read_item_stack(r)?;
    let show_notification = r.read_bool()?;
    Ok(ShapedRecipe1211 {
        group,
        category,
        width,
        height,
        ingredients,
        result,
        show_notification,
    })
}

fn read_shapeless_body(r: &mut WireReader<'_>) -> Result<ShapelessRecipe1211, ProtoError> {
    let group = r.read_string()?;
    let category = read_in_range(r, 0, 3)?;
    let count = read_bounded_count(r)?;
    let mut ingredients = Vec::with_capacity(count);
    for _ in 0..count {
        ingredients.push(read_ingredient(r)?);
    }
    let result = read_item_stack(r)?;
    Ok(ShapelessRecipe1211 {
        group,
        category,
        ingredients,
        result,
    })
}

fn read_cooking_body(r: &mut WireReader<'_>) -> Result<SimpleCookingRecipe1211, ProtoError> {
    let group = r.read_string()?;
    let category = read_in_range(r, 0, 2)?;
    let ingredient = read_ingredient(r)?;
    let result = read_item_stack(r)?;
    let experience = read_finite_f32(r)?;
    let cooking_time = read_non_negative(r)?;
    Ok(SimpleCookingRecipe1211 {
        group,
        category,
        ingredient,
        result,
        experience,
        cooking_time,
    })
}

fn read_stonecutting_body(r: &mut WireReader<'_>) -> Result<StonecuttingRecipe1211, ProtoError> {
    let group = r.read_string()?;
    let ingredient = read_ingredient(r)?;
    let result = read_item_stack(r)?;
    Ok(StonecuttingRecipe1211 {
        group,
        ingredient,
        result,
    })
}

fn decode_recipe(r: &mut WireReader<'_>, serializer_id: i32) -> Result<Recipe1211, ProtoError> {
    match serializer_id {
        SERIALIZER_CRAFTING_SHAPED => Ok(Recipe1211::CraftingShaped(read_shaped_body(r)?)),
        SERIALIZER_CRAFTING_SHAPELESS => {
            Ok(Recipe1211::CraftingShapeless(read_shapeless_body(r)?))
        }
        SERIALIZER_SMELTING => Ok(Recipe1211::Smelting(read_cooking_body(r)?)),
        SERIALIZER_BLASTING => Ok(Recipe1211::Blasting(read_cooking_body(r)?)),
        SERIALIZER_SMOKING => Ok(Recipe1211::Smoking(read_cooking_body(r)?)),
        SERIALIZER_CAMPFIRE_COOKING => Ok(Recipe1211::CampfireCooking(read_cooking_body(r)?)),
        SERIALIZER_STONECUTTING => Ok(Recipe1211::Stonecutting(read_stonecutting_body(r)?)),
        _ => Err(ProtoError::InvalidData),
    }
}

/// Verified Minecraft 1.21.1 `minecraft:item` registry IDs used by the
/// starter survival recipes. Values match the generated 1.21.1
/// `registries.json` `minecraft:item` table (also mirrored in
/// `mchyper-server`'s generated `ITEM_REGISTRY`).
pub fn vanilla_item_id(name: &str) -> Option<i32> {
    match name {
        "minecraft:air" => Some(0),
        "minecraft:stone" => Some(1),
        "minecraft:cobblestone" => Some(35),
        "minecraft:oak_planks" => Some(36),
        "minecraft:iron_ore" => Some(64),
        "minecraft:deepslate_iron_ore" => Some(65),
        "minecraft:oak_log" => Some(132),
        "minecraft:torch" => Some(291),
        "minecraft:crafting_table" => Some(300),
        "minecraft:furnace" => Some(302),
        "minecraft:coal" => Some(803),
        "minecraft:charcoal" => Some(804),
        "minecraft:raw_iron" => Some(810),
        "minecraft:iron_ingot" => Some(811),
        "minecraft:gold_ingot" => Some(815),
        "minecraft:wooden_pickaxe" => Some(820),
        "minecraft:stone_pickaxe" => Some(825),
        "minecraft:stick" => Some(848),
        _ => None,
    }
}

/// Starter survival recipe table for Vanilla 1.21.1, built with the
/// verified [`vanilla_item_id`] lookup. Returns `None` if the lookup fails
/// to resolve a recipe's item name.
pub fn starter_vanilla_1_21_1_recipes() -> UpdateRecipes1211S2C {
    starter_vanilla_1_21_1_recipes_with(vanilla_item_id)
        .expect("verified 1.21.1 item IDs cover every starter recipe")
}

/// Starter survival recipe table built through a caller-supplied item-ID
/// lookup (for modded registries or other verified item tables). Returns
/// `None` when any referenced item name is missing from `lookup`.
pub fn starter_vanilla_1_21_1_recipes_with<F>(lookup: F) -> Option<UpdateRecipes1211S2C>
where
    F: Fn(&str) -> Option<i32>,
{
    let stack = |name: &str, count: i32| -> Option<ItemStack1211> {
        Some(ItemStack1211::new(lookup(name)?, count))
    };
    let single = |name: &str| -> Option<Ingredient1211> {
        Some(Ingredient1211::single(lookup(name)?))
    };

    let mut recipes = Vec::new();

    // Oak log -> 4 oak planks (shapeless).
    recipes.push(RecipeHolder1211 {
        id: "minecraft:oak_planks".to_owned(),
        recipe: Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
            group: "planks".to_owned(),
            category: CRAFTING_CATEGORY_BUILDING,
            ingredients: vec![single("minecraft:oak_log")?],
            result: stack("minecraft:oak_planks", 4)?,
        }),
    });

    // 2x2 oak planks -> crafting table.
    {
        let plank = single("minecraft:oak_planks")?;
        recipes.push(RecipeHolder1211 {
            id: "minecraft:crafting_table".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: "crafting_table".to_owned(),
                category: CRAFTING_CATEGORY_MISC,
                width: 2,
                height: 2,
                ingredients: vec![plank.clone(), plank.clone(), plank.clone(), plank],
                result: stack("minecraft:crafting_table", 1)?,
                show_notification: true,
            }),
        });
    }

    // 2 oak planks stacked vertically -> 4 sticks.
    {
        let plank = single("minecraft:oak_planks")?;
        recipes.push(RecipeHolder1211 {
            id: "minecraft:stick".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: "sticks".to_owned(),
                category: CRAFTING_CATEGORY_MISC,
                width: 1,
                height: 2,
                ingredients: vec![plank.clone(), plank],
                result: stack("minecraft:stick", 4)?,
                show_notification: true,
            }),
        });
    }

    // Coal or charcoal above a stick -> 4 torches.
    recipes.push(RecipeHolder1211 {
        id: "minecraft:torch".to_owned(),
        recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
            group: String::new(),
            category: CRAFTING_CATEGORY_MISC,
            width: 1,
            height: 2,
            ingredients: vec![
                Ingredient1211 {
                    items: vec![
                        stack("minecraft:coal", 1)?,
                        stack("minecraft:charcoal", 1)?,
                    ],
                },
                single("minecraft:stick")?,
            ],
            result: stack("minecraft:torch", 4)?,
            show_notification: true,
        }),
    });

    // 3x3 cobblestone ring -> furnace.
    {
        let cobble = single("minecraft:cobblestone")?;
        recipes.push(RecipeHolder1211 {
            id: "minecraft:furnace".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: String::new(),
                category: CRAFTING_CATEGORY_MISC,
                width: 3,
                height: 3,
                ingredients: vec![
                    cobble.clone(),
                    cobble.clone(),
                    cobble.clone(),
                    cobble.clone(),
                    Ingredient1211::empty(),
                    cobble.clone(),
                    cobble.clone(),
                    cobble.clone(),
                    cobble,
                ],
                result: stack("minecraft:furnace", 1)?,
                show_notification: true,
            }),
        });
    }

    // 3 oak planks above two sticks -> wooden pickaxe.
    {
        let plank = single("minecraft:oak_planks")?;
        let stick = single("minecraft:stick")?;
        recipes.push(RecipeHolder1211 {
            id: "minecraft:wooden_pickaxe".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: String::new(),
                category: CRAFTING_CATEGORY_EQUIPMENT,
                width: 3,
                height: 3,
                ingredients: vec![
                    plank.clone(),
                    plank.clone(),
                    plank,
                    Ingredient1211::empty(),
                    stick.clone(),
                    Ingredient1211::empty(),
                    Ingredient1211::empty(),
                    stick,
                    Ingredient1211::empty(),
                ],
                result: stack("minecraft:wooden_pickaxe", 1)?,
                show_notification: true,
            }),
        });
    }

    // 3 cobblestone above two sticks -> stone pickaxe.
    {
        let cobble = single("minecraft:cobblestone")?;
        let stick = single("minecraft:stick")?;
        recipes.push(RecipeHolder1211 {
            id: "minecraft:stone_pickaxe".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: String::new(),
                category: CRAFTING_CATEGORY_EQUIPMENT,
                width: 3,
                height: 3,
                ingredients: vec![
                    cobble.clone(),
                    cobble.clone(),
                    cobble,
                    Ingredient1211::empty(),
                    stick.clone(),
                    Ingredient1211::empty(),
                    Ingredient1211::empty(),
                    stick,
                    Ingredient1211::empty(),
                ],
                result: stack("minecraft:stone_pickaxe", 1)?,
                show_notification: true,
            }),
        });
    }

    // Cobblestone -> stone (smelting).
    recipes.push(RecipeHolder1211 {
        id: "minecraft:stone".to_owned(),
        recipe: Recipe1211::Smelting(SimpleCookingRecipe1211 {
            group: String::new(),
            category: COOKING_CATEGORY_BLOCKS,
            ingredient: single("minecraft:cobblestone")?,
            result: stack("minecraft:stone", 1)?,
            experience: 0.1,
            cooking_time: 200,
        }),
    });

    // Iron ore -> iron ingot (smelting).
    recipes.push(RecipeHolder1211 {
        id: "minecraft:iron_ingot_from_smelting_iron_ore".to_owned(),
        recipe: Recipe1211::Smelting(SimpleCookingRecipe1211 {
            group: String::new(),
            category: COOKING_CATEGORY_MISC,
            ingredient: single("minecraft:iron_ore")?,
            result: stack("minecraft:iron_ingot", 1)?,
            experience: 0.7,
            cooking_time: 200,
        }),
    });

    // Oak log -> charcoal (smelting).
    recipes.push(RecipeHolder1211 {
        id: "minecraft:charcoal".to_owned(),
        recipe: Recipe1211::Smelting(SimpleCookingRecipe1211 {
            group: String::new(),
            category: COOKING_CATEGORY_MISC,
            ingredient: single("minecraft:oak_log")?,
            result: stack("minecraft:charcoal", 1)?,
            experience: 0.15,
            cooking_time: 200,
        }),
    });

    Some(UpdateRecipes1211S2C { recipes })
}
