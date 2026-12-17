//! Wire proofs for the exact Minecraft 1.21.1 / NeoForge 21.1.267
//! `ClientboundUpdateRecipesPacket` (Play S2C `0x77`) and
//! `RecipeHolder.STREAM_CODEC` codec in `mchyper_proto::recipe_1_21_1`.

use mchyper_proto::ProtoError;
use mchyper_proto::codec::WireWriter;
use mchyper_proto::packets::Packet;
use mchyper_proto::recipe_1_21_1::{
    CRAFTING_CATEGORY_BUILDING, CRAFTING_CATEGORY_EQUIPMENT, CRAFTING_CATEGORY_MISC,
    CRAFTING_CATEGORY_REDSTONE, COOKING_CATEGORY_BLOCKS, COOKING_CATEGORY_FOOD, COOKING_CATEGORY_MISC,
    Ingredient1211, ItemStack1211, Recipe1211, RecipeHolder1211, SERIALIZER_BLASTING,
    SERIALIZER_CAMPFIRE_COOKING, SERIALIZER_CRAFTING_SHAPED, SERIALIZER_CRAFTING_SHAPELESS,
    SERIALIZER_SMELTING, SERIALIZER_SMOKING, SERIALIZER_STONECUTTING, ShapedRecipe1211,
    ShapelessRecipe1211, SimpleCookingRecipe1211, StonecuttingRecipe1211, UPDATE_RECIPES_PACKET_ID,
    UpdateRecipes1211S2C, starter_vanilla_1_21_1_recipes, starter_vanilla_1_21_1_recipes_with,
    vanilla_item_id,
};
use mchyper_proto::encode_varint;

fn cooking_holder(
    id: &str,
    serializer: i32,
    category: i32,
    experience: f32,
    cooking_time: i32,
) -> RecipeHolder1211 {
    let body = SimpleCookingRecipe1211 {
        group: String::new(),
        category,
        ingredient: Ingredient1211::empty(),
        result: ItemStack1211::empty(),
        experience,
        cooking_time,
    };
    let recipe = match serializer {
        SERIALIZER_SMELTING => Recipe1211::Smelting(body),
        SERIALIZER_BLASTING => Recipe1211::Blasting(body),
        SERIALIZER_SMOKING => Recipe1211::Smoking(body),
        SERIALIZER_CAMPFIRE_COOKING => Recipe1211::CampfireCooking(body),
        other => panic!("not a cooking serializer: {other}"),
    };
    RecipeHolder1211 {
        id: id.to_owned(),
        recipe,
    }
}

fn valid_shaped_with_id(id: &str) -> UpdateRecipes1211S2C {
    UpdateRecipes1211S2C {
        recipes: vec![RecipeHolder1211 {
            id: id.to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: String::new(),
                category: CRAFTING_CATEGORY_BUILDING,
                width: 1,
                height: 1,
                ingredients: vec![Ingredient1211::empty()],
                result: ItemStack1211::empty(),
                show_notification: false,
            }),
        }],
    }
}

fn valid_shapeless_with_category(category: i32) -> UpdateRecipes1211S2C {
    UpdateRecipes1211S2C {
        recipes: vec![RecipeHolder1211 {
            id: "a:b".to_owned(),
            recipe: Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
                group: String::new(),
                category,
                ingredients: vec![Ingredient1211::empty()],
                result: ItemStack1211::empty(),
            }),
        }],
    }
}

fn stonecutting_ingredient_wire(ingredient_bytes: &[u8]) -> Vec<u8> {
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("a:b");
    w.write_varint(SERIALIZER_STONECUTTING);
    w.write_string("");
    w.write_raw(ingredient_bytes);
    w.write_varint(0);
    w.into_bytes()
}

fn sample_all_serializers() -> UpdateRecipes1211S2C {
    UpdateRecipes1211S2C {
        recipes: vec![
            RecipeHolder1211 {
                id: "minecraft:oak_planks".to_owned(),
                recipe: Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
                    group: "planks".to_owned(),
                    category: CRAFTING_CATEGORY_BUILDING,
                    ingredients: vec![Ingredient1211::single(132)],
                    result: ItemStack1211::new(36, 4),
                }),
            },
            RecipeHolder1211 {
                id: "minecraft:torch".to_owned(),
                recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                    group: String::new(),
                    category: CRAFTING_CATEGORY_MISC,
                    width: 1,
                    height: 2,
                    ingredients: vec![
                        Ingredient1211 {
                            items: vec![ItemStack1211::new(803, 1), ItemStack1211::new(804, 1)],
                        },
                        Ingredient1211::single(848),
                    ],
                    result: ItemStack1211::new(291, 4),
                    show_notification: true,
                }),
            },
            RecipeHolder1211 {
                id: "minecraft:stone".to_owned(),
                recipe: Recipe1211::Smelting(SimpleCookingRecipe1211 {
                    group: String::new(),
                    category: COOKING_CATEGORY_BLOCKS,
                    ingredient: Ingredient1211::single(35),
                    result: ItemStack1211::new(1, 1),
                    experience: 0.1,
                    cooking_time: 200,
                }),
            },
            cooking_holder(
                "minecraft:iron_ingot",
                SERIALIZER_BLASTING,
                COOKING_CATEGORY_MISC,
                0.7,
                100,
            ),
            cooking_holder(
                "minecraft:cooked_beef",
                SERIALIZER_SMOKING,
                COOKING_CATEGORY_FOOD,
                0.35,
                100,
            ),
            cooking_holder(
                "minecraft:cooked_porkchop",
                SERIALIZER_CAMPFIRE_COOKING,
                COOKING_CATEGORY_FOOD,
                0.35,
                600,
            ),
            RecipeHolder1211 {
                id: "minecraft:stone_bricks".to_owned(),
                recipe: Recipe1211::Stonecutting(StonecuttingRecipe1211 {
                    group: "stone_bricks".to_owned(),
                    ingredient: Ingredient1211 {
                        items: vec![
                            ItemStack1211::new(1, 1),
                            ItemStack1211::new(35, 1),
                            ItemStack1211::empty(),
                        ],
                    },
                    result: ItemStack1211::new(36, 16),
                }),
            },
        ],
    }
}

#[test]
fn packet_id_and_empty_packet_are_exact() {
    assert_eq!(UPDATE_RECIPES_PACKET_ID, 0x77);
    assert_eq!(UpdateRecipes1211S2C::ID, 0x77);
    let empty = UpdateRecipes1211S2C::default();
    assert_eq!(empty.encode(), vec![0x00]);
    assert_eq!(UpdateRecipes1211S2C::decode(&[0x00]), Ok(empty));
}

#[test]
fn exact_bytes_for_minimal_shaped_recipe() {
    let packet = UpdateRecipes1211S2C {
        recipes: vec![RecipeHolder1211 {
            id: "x:y".to_owned(),
            recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                group: "g".to_owned(),
                category: CRAFTING_CATEGORY_EQUIPMENT,
                width: 2,
                height: 1,
                ingredients: vec![Ingredient1211::empty(), Ingredient1211::empty()],
                result: ItemStack1211::empty(),
                show_notification: false,
            }),
        }],
    };
    let expected = vec![
        0x01, 0x03, 0x78, 0x3a, 0x79, // count=1, id "x:y"
        0x00, // serializer crafting_shaped
        0x01, 0x67, // group "g"
        0x02, // category Equipment
        0x02, 0x01, // width 2, height 1
        0x00, 0x00, // two empty ingredients
        0x00, // empty result stack
        0x00, // show_notification false
    ];
    assert_eq!(packet.encode(), expected);
    assert_eq!(UpdateRecipes1211S2C::decode(&expected), Ok(packet));
}

#[test]
fn exact_bytes_for_minimal_shapeless_recipe() {
    let packet = UpdateRecipes1211S2C {
        recipes: vec![RecipeHolder1211 {
            id: "a:b".to_owned(),
            recipe: Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
                group: String::new(),
                category: CRAFTING_CATEGORY_MISC,
                ingredients: vec![Ingredient1211::single(36)],
                result: ItemStack1211::new(1, 2),
            }),
        }],
    };
    let expected = vec![
        0x01, 0x03, 0x61, 0x3a, 0x62, // count=1, id "a:b"
        0x01, // serializer crafting_shapeless
        0x00, // group ""
        0x03, // category Misc
        0x01, // shapeless ingredient count 1
        0x01, // Ingredient items count 1
        0x01, 0x24, 0x00, 0x00, // ItemStack count 1, item 36, empty patch
        0x02, 0x01, 0x00, 0x00, // result count 2, item 1, empty patch
    ];
    assert_eq!(packet.encode(), expected);
    assert_eq!(UpdateRecipes1211S2C::decode(&expected), Ok(packet));
}

#[test]
fn exact_bytes_for_smelting_and_cooking_serializers() {
    let packet = UpdateRecipes1211S2C {
        recipes: vec![cooking_holder(
            "c:d",
            SERIALIZER_SMELTING,
            COOKING_CATEGORY_FOOD,
            1.0,
            200,
        )],
    };
    let expected = vec![
        0x01, 0x03, 0x63, 0x3a, 0x64, // count=1, id "c:d"
        0x0f, // serializer smelting
        0x00, // group ""
        0x00, // category Food
        0x00, // ingredient count 0
        0x00, // empty result stack
        0x3f, 0x80, 0x00, 0x00, // experience 1.0f32 big-endian
        0xc8, 0x01, // cooking time 200
    ];
    assert_eq!(packet.encode(), expected);
    assert_eq!(UpdateRecipes1211S2C::decode(&expected), Ok(packet));

    for (serializer, byte) in [
        (SERIALIZER_SMELTING, 0x0f),
        (SERIALIZER_BLASTING, 0x10),
        (SERIALIZER_SMOKING, 0x11),
        (SERIALIZER_CAMPFIRE_COOKING, 0x12),
    ] {
        let packet = UpdateRecipes1211S2C {
            recipes: vec![cooking_holder("c:d", serializer, COOKING_CATEGORY_FOOD, 0.0, 0)],
        };
        let expected = vec![
            0x01, 0x03, 0x63, 0x3a, 0x64, byte, // id + serializer
            0x00, 0x00, // group + category
            0x00, // ingredient count 0
            0x00, // empty result
            0x00, 0x00, 0x00, 0x00, // experience 0.0
            0x00, // cooking time 0
        ];
        assert_eq!(packet.encode(), expected, "serializer {serializer}");
        assert_eq!(UpdateRecipes1211S2C::decode(&expected), Ok(packet));
    }
}

#[test]
fn exact_bytes_for_minimal_stonecutting_recipe() {
    let packet = UpdateRecipes1211S2C {
        recipes: vec![RecipeHolder1211 {
            id: "e:f".to_owned(),
            recipe: Recipe1211::Stonecutting(StonecuttingRecipe1211 {
                group: String::new(),
                ingredient: Ingredient1211::empty(),
                result: ItemStack1211::empty(),
            }),
        }],
    };
    let expected = vec![
        0x01, 0x03, 0x65, 0x3a, 0x66, // count=1, id "e:f"
        0x13, // serializer stonecutting
        0x00, // group ""
        0x00, // ingredient count 0
        0x00, // empty result stack
    ];
    assert_eq!(packet.encode(), expected);
    assert_eq!(UpdateRecipes1211S2C::decode(&expected), Ok(packet));
}

#[test]
fn roundtrips_every_serializer_variant() {
    assert_eq!(
        Recipe1211::CraftingShaped(ShapedRecipe1211 {
            group: String::new(),
            category: 0,
            width: 1,
            height: 1,
            ingredients: vec![Ingredient1211::empty()],
            result: ItemStack1211::empty(),
            show_notification: false,
        })
        .serializer_id(),
        SERIALIZER_CRAFTING_SHAPED
    );
    assert_eq!(
        Recipe1211::CraftingShapeless(ShapelessRecipe1211 {
            group: String::new(),
            category: 0,
            ingredients: Vec::new(),
            result: ItemStack1211::empty(),
        })
        .serializer_id(),
        SERIALIZER_CRAFTING_SHAPELESS
    );
    assert_eq!(
        cooking_holder("a:b", SERIALIZER_SMELTING, 0, 0.0, 0)
            .recipe
            .serializer_id(),
        SERIALIZER_SMELTING
    );
    assert_eq!(
        cooking_holder("a:b", SERIALIZER_BLASTING, 0, 0.0, 0)
            .recipe
            .serializer_id(),
        SERIALIZER_BLASTING
    );
    assert_eq!(
        cooking_holder("a:b", SERIALIZER_SMOKING, 0, 0.0, 0)
            .recipe
            .serializer_id(),
        SERIALIZER_SMOKING
    );
    assert_eq!(
        cooking_holder("a:b", SERIALIZER_CAMPFIRE_COOKING, 0, 0.0, 0)
            .recipe
            .serializer_id(),
        SERIALIZER_CAMPFIRE_COOKING
    );
    assert_eq!(
        Recipe1211::Stonecutting(StonecuttingRecipe1211 {
            group: String::new(),
            ingredient: Ingredient1211::empty(),
            result: ItemStack1211::empty(),
        })
        .serializer_id(),
        SERIALIZER_STONECUTTING
    );

    // Categories all valid at the boundaries.
    assert_eq!(CRAFTING_CATEGORY_BUILDING, 0);
    assert_eq!(CRAFTING_CATEGORY_REDSTONE, 1);
    assert_eq!(CRAFTING_CATEGORY_EQUIPMENT, 2);
    assert_eq!(CRAFTING_CATEGORY_MISC, 3);
    assert_eq!(COOKING_CATEGORY_FOOD, 0);
    assert_eq!(COOKING_CATEGORY_BLOCKS, 1);
    assert_eq!(COOKING_CATEGORY_MISC, 2);

    let packet = sample_all_serializers();
    let encoded = packet.encode();
    let decoded = UpdateRecipes1211S2C::decode(&encoded).expect("decode all serializers");
    assert_eq!(decoded, packet);
}

#[test]
fn rejects_bad_packet_counts_and_trailing_bytes() {
    assert_eq!(UpdateRecipes1211S2C::decode(&[]), Err(ProtoError::Truncated));

    let mut w = WireWriter::new();
    w.write_varint(-1);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    // Five declared recipes with no bytes left: rejected before allocation.
    let mut w = WireWriter::new();
    w.write_varint(5);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&w.into_bytes()),
        Err(ProtoError::Truncated)
    );

    assert_eq!(
        UpdateRecipes1211S2C::decode(&[0x01]),
        Err(ProtoError::Truncated)
    );
    assert_eq!(
        UpdateRecipes1211S2C::decode(&[0x00, 0x00]),
        Err(ProtoError::TrailingBytes)
    );
    assert_eq!(
        UpdateRecipes1211S2C::decode(&[0x00, 0xff]),
        Err(ProtoError::TrailingBytes)
    );
}

#[test]
fn rejects_invalid_resource_locations_and_utf8() {
    for bad in [
        "",
        "missingcolon",
        ":path",
        "ns:path:extra",
        "ns:path with space",
        "ns:bad!",
        "Upper:path",
        "ns:Upper",
        "ns:path?x",
        "ns\\:path",
    ] {
        assert_eq!(
            UpdateRecipes1211S2C::decode(&valid_shaped_with_id(bad).encode()),
            Err(ProtoError::InvalidData),
            "id {bad:?} must be rejected"
        );
    }

    // Invalid UTF-8 in the recipe ID.
    assert_eq!(
        UpdateRecipes1211S2C::decode(&[0x01, 0x02, 0xff, 0xfe]),
        Err(ProtoError::InvalidUtf8)
    );

    // Valid locations round-trip, including slash paths and an empty path
    // (ResourceLocation.isValidPath("") is true in 1.21.1).
    for good in [
        "a:b",
        "minecraft:oak_planks",
        "mymod:path/to/item.v2-a_1",
        "minecraft:",
    ] {
        let packet = valid_shaped_with_id(good);
        let bytes = packet.encode();
        assert_eq!(
            UpdateRecipes1211S2C::decode(&bytes),
            Ok(packet),
            "id {good:?} must round-trip"
        );
    }
}

#[test]
fn rejects_unknown_or_truncated_serializers() {
    for serializer in [2, 3, 14, 20, 21, -1, i32::MAX] {
        let mut w = WireWriter::new();
        w.write_varint(1);
        w.write_string("a:b");
        w.write_varint(serializer);
        assert_eq!(
            UpdateRecipes1211S2C::decode(&w.into_bytes()),
            Err(ProtoError::InvalidData),
            "serializer {serializer} must be rejected"
        );
    }

    for serializer in [
        SERIALIZER_CRAFTING_SHAPED,
        SERIALIZER_CRAFTING_SHAPELESS,
        SERIALIZER_SMELTING,
        SERIALIZER_BLASTING,
        SERIALIZER_SMOKING,
        SERIALIZER_CAMPFIRE_COOKING,
        SERIALIZER_STONECUTTING,
    ] {
        let mut w = WireWriter::new();
        w.write_varint(1);
        w.write_string("a:b");
        w.write_varint(serializer);
        assert_eq!(
            UpdateRecipes1211S2C::decode(&w.into_bytes()),
            Err(ProtoError::Truncated),
            "serializer {serializer} missing body must be truncated"
        );
    }
}

#[test]
fn rejects_out_of_range_categories() {
    for bad in [-1, 4, 127] {
        let shaped = UpdateRecipes1211S2C {
            recipes: vec![RecipeHolder1211 {
                id: "a:b".to_owned(),
                recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                    group: String::new(),
                    category: bad,
                    width: 1,
                    height: 1,
                    ingredients: vec![Ingredient1211::empty()],
                    result: ItemStack1211::empty(),
                    show_notification: false,
                }),
            }],
        };
        assert_eq!(
            UpdateRecipes1211S2C::decode(&shaped.encode()),
            Err(ProtoError::InvalidData),
            "shaped category {bad} must be rejected"
        );
        assert_eq!(
            UpdateRecipes1211S2C::decode(&valid_shapeless_with_category(bad).encode()),
            Err(ProtoError::InvalidData),
            "shapeless category {bad} must be rejected"
        );
    }

    for bad in [-1, 3, 99] {
        for serializer in [
            SERIALIZER_SMELTING,
            SERIALIZER_BLASTING,
            SERIALIZER_SMOKING,
            SERIALIZER_CAMPFIRE_COOKING,
        ] {
            let packet = UpdateRecipes1211S2C {
                recipes: vec![cooking_holder("a:b", serializer, bad, 0.0, 0)],
            };
            assert_eq!(
                UpdateRecipes1211S2C::decode(&packet.encode()),
                Err(ProtoError::InvalidData),
                "cooking serializer {serializer} category {bad} must be rejected"
            );
        }
    }
}

#[test]
fn rejects_bad_shaped_dimensions() {
    for (width, height) in [
        (0, 1),
        (1, 0),
        (0, 0),
        (4, 1),
        (1, 4),
        (3, 4),
        (-1, 1),
        (1, -1),
    ] {
        let packet = UpdateRecipes1211S2C {
            recipes: vec![RecipeHolder1211 {
                id: "a:b".to_owned(),
                recipe: Recipe1211::CraftingShaped(ShapedRecipe1211 {
                    group: String::new(),
                    category: CRAFTING_CATEGORY_BUILDING,
                    width,
                    height,
                    ingredients: Vec::new(),
                    result: ItemStack1211::empty(),
                    show_notification: false,
                }),
            }],
        };
        assert_eq!(
            UpdateRecipes1211S2C::decode(&packet.encode()),
            Err(ProtoError::InvalidData),
            "dimensions {width}x{height} must be rejected"
        );
    }

    // Width*height slots declared, but only 3 ingredients followed by
    // result + bool bytes: runs out before all slots and bool are read.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("a:b");
    w.write_varint(SERIALIZER_CRAFTING_SHAPED);
    w.write_string("");
    w.write_varint(0);
    w.write_varint(2);
    w.write_varint(2);
    for _ in 0..3 {
        w.write_varint(0);
    }
    w.write_varint(0); // intended result, consumed as 4th ingredient
    w.write_u8(1); // intended bool, consumed as result
    assert!(UpdateRecipes1211S2C::decode(&w.into_bytes()).is_err());
}

#[test]
fn rejects_bad_ingredient_counts_and_item_stacks() {
    // Negative ingredient count.
    assert_eq!(
        UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&encode_varint(-1))),
        Err(ProtoError::InvalidData)
    );

    // Negative stack count.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(-1);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&w.into_bytes())),
        Err(ProtoError::InvalidData)
    );

    // Positive stack count with negative item ID.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_varint(1);
    w.write_varint(-1);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&w.into_bytes())),
        Err(ProtoError::InvalidData)
    );

    // Non-zero added component patch count (positive, negative).
    for added in [1, -1] {
        let mut w = WireWriter::new();
        w.write_varint(1);
        w.write_varint(1);
        w.write_varint(1);
        w.write_varint(added);
        assert_eq!(
            UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&w.into_bytes())),
            Err(ProtoError::InvalidData),
            "added patch count {added} must be rejected"
        );
    }

    // Non-zero removed component patch count (positive, negative).
    for removed in [1, -1] {
        let mut w = WireWriter::new();
        w.write_varint(1);
        w.write_varint(1);
        w.write_varint(1);
        w.write_varint(0);
        w.write_varint(removed);
        assert_eq!(
            UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&w.into_bytes())),
            Err(ProtoError::InvalidData),
            "removed patch count {removed} must be rejected"
        );
    }

    // Positive stack count missing item ID / patch fields.
    for bytes in [
        vec![0x01, 0x01],                               // count 1, no item id
        vec![0x01, 0x01, 0x01, 0x00],                   // no removed count
        vec![0x01, 0x01, 0x01, 0x00, 0x00, 0x01],       // extra beyond ingredient
    ] {
        let result = UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&bytes));
        assert!(result.is_err(), "bytes {bytes:?} must fail");
    }

    // Positive ingredient count declared but no item stack bytes.
    let mut w = WireWriter::new();
    w.write_varint(3);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&stonecutting_ingredient_wire(&w.into_bytes())),
        Err(ProtoError::Truncated)
    );
}

#[test]
fn rejects_bad_booleans_and_non_finite_or_negative_cooking_fields() {
    // show_notification byte other than 0/1.
    let mut w = WireWriter::new();
    w.write_varint(1);
    w.write_string("a:b");
    w.write_varint(SERIALIZER_CRAFTING_SHAPED);
    w.write_string("");
    w.write_varint(0);
    w.write_varint(1);
    w.write_varint(1);
    w.write_varint(0); // ingredient empty
    w.write_varint(0); // result empty
    w.write_u8(2); // bad bool
    assert_eq!(
        UpdateRecipes1211S2C::decode(&w.into_bytes()),
        Err(ProtoError::InvalidData)
    );

    for bad_experience in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let packet = UpdateRecipes1211S2C {
            recipes: vec![cooking_holder(
                "a:b",
                SERIALIZER_SMELTING,
                COOKING_CATEGORY_FOOD,
                bad_experience,
                200,
            )],
        };
        assert_eq!(
            UpdateRecipes1211S2C::decode(&packet.encode()),
            Err(ProtoError::InvalidData),
            "experience {bad_experience} must be rejected"
        );
    }

    for serializer in [
        SERIALIZER_SMELTING,
        SERIALIZER_BLASTING,
        SERIALIZER_SMOKING,
        SERIALIZER_CAMPFIRE_COOKING,
    ] {
        let packet = UpdateRecipes1211S2C {
            recipes: vec![cooking_holder(
                "a:b",
                serializer,
                COOKING_CATEGORY_FOOD,
                0.0,
                -1,
            )],
        };
        assert_eq!(
            UpdateRecipes1211S2C::decode(&packet.encode()),
            Err(ProtoError::InvalidData),
            "serializer {serializer} negative cooking time must be rejected"
        );
    }

    // Truncated experience and cooking time.
    let packet = UpdateRecipes1211S2C {
        recipes: vec![cooking_holder("a:b", SERIALIZER_SMELTING, 0, 1.0, 200)],
    };
    let encoded = packet.encode();
    for cut in 1..encoded.len() {
        assert!(
            UpdateRecipes1211S2C::decode(&encoded[..cut]).is_err(),
            "cut {cut}"
        );
    }
}

#[test]
fn rejects_every_truncation_and_trailing_byte() {
    let packet = sample_all_serializers();
    let encoded = packet.encode();
    assert_eq!(UpdateRecipes1211S2C::decode(&encoded), Ok(packet.clone()));

    for cut in 0..encoded.len() {
        assert!(
            UpdateRecipes1211S2C::decode(&encoded[..cut]).is_err(),
            "packet cut {cut} must be rejected"
        );
    }
    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert_eq!(
        UpdateRecipes1211S2C::decode(&trailing),
        Err(ProtoError::TrailingBytes)
    );

    for holder in &packet.recipes {
        let single = UpdateRecipes1211S2C {
            recipes: vec![holder.clone()],
        };
        let bytes = single.encode();
        assert_eq!(UpdateRecipes1211S2C::decode(&bytes), Ok(single));
        for cut in 0..bytes.len() {
            assert!(
                UpdateRecipes1211S2C::decode(&bytes[..cut]).is_err(),
                "recipe {} cut {cut} must be rejected",
                holder.id
            );
        }
        let mut extra = bytes;
        extra.push(0x00);
        assert_eq!(
            UpdateRecipes1211S2C::decode(&extra),
            Err(ProtoError::TrailingBytes),
            "recipe {} trailing byte must be rejected",
            holder.id
        );
    }
}

#[test]
fn starter_recipes_use_verified_item_ids_and_roundtrip() {
    let verified = [
        ("minecraft:air", 0),
        ("minecraft:stone", 1),
        ("minecraft:cobblestone", 35),
        ("minecraft:oak_planks", 36),
        ("minecraft:iron_ore", 64),
        ("minecraft:deepslate_iron_ore", 65),
        ("minecraft:oak_log", 132),
        ("minecraft:torch", 291),
        ("minecraft:crafting_table", 300),
        ("minecraft:furnace", 302),
        ("minecraft:coal", 803),
        ("minecraft:charcoal", 804),
        ("minecraft:raw_iron", 810),
        ("minecraft:iron_ingot", 811),
        ("minecraft:gold_ingot", 815),
        ("minecraft:wooden_pickaxe", 820),
        ("minecraft:stone_pickaxe", 825),
        ("minecraft:stick", 848),
    ];
    for (name, id) in verified {
        assert_eq!(vanilla_item_id(name), Some(id), "item {name}");
    }
    assert_eq!(vanilla_item_id("minecraft:missing"), None);
    assert_eq!(vanilla_item_id("stone"), None);

    let packet = starter_vanilla_1_21_1_recipes();
    assert_eq!(packet.recipes.len(), 10);
    let ids: Vec<&str> = packet.recipes.iter().map(|h| h.id.as_str()).collect();
    for expected in [
        "minecraft:oak_planks",
        "minecraft:crafting_table",
        "minecraft:stick",
        "minecraft:torch",
        "minecraft:furnace",
        "minecraft:wooden_pickaxe",
        "minecraft:stone_pickaxe",
        "minecraft:stone",
        "minecraft:iron_ingot_from_smelting_iron_ore",
        "minecraft:charcoal",
    ] {
        assert!(ids.contains(&expected), "starter recipe {expected}");
    }
    for holder in &packet.recipes {
        assert!(holder.id.starts_with("minecraft:"), "{}", holder.id);
    }

    let encoded = packet.encode();
    assert!(!encoded.is_empty());
    let decoded = UpdateRecipes1211S2C::decode(&encoded).expect("decode starter recipes");
    assert_eq!(decoded, packet);

    // Every prefix is rejected (strict fail-closed on truncation).
    for cut in 0..encoded.len() {
        assert!(
            UpdateRecipes1211S2C::decode(&encoded[..cut]).is_err(),
            "starter cut {cut}"
        );
    }

    // Custom lookup closure maps every item name to ID 42.
    let custom = starter_vanilla_1_21_1_recipes_with(|_| Some(42)).expect("custom lookup");
    assert_eq!(custom.recipes.len(), 10);
    let custom_bytes = custom.encode();
    assert_eq!(
        UpdateRecipes1211S2C::decode(&custom_bytes).expect("decode custom lookup"),
        custom
    );

    // Missing item name returns None.
    let missing = starter_vanilla_1_21_1_recipes_with(|name| {
        if name == "minecraft:stick" {
            None
        } else {
            vanilla_item_id(name)
        }
    });
    assert!(missing.is_none());
}
