//! Vanilla block classes recognised by Velors's behaviour port.
//!
//! Each block's exported class chain (most derived first) is matched against
//! this list: `class` is the most derived recognised class (it selects the
//! ported overrides), and `instance_of` answers Java `instanceof` checks such
//! as `state.getBlock() instanceof LeavesBlock` for any recognised ancestor.
//!
//! Bedrock harmonization: Bedrock has no block classes, so the Java chain
//! stays the identity the port dispatches on wherever it is known (the
//! prepared behaviour bundle, the name-known snapshot chains in
//! velors-items, and the recipe class-tag families); this module is the
//! single owner that resolves a chain of Java names into the primary class,
//! the recognised chain and its [`ClassSet`], so loaders and the snapshot
//! cache cannot drift apart. Unrecognised names are skipped, never guessed:
//! a block whose chain resolves to nothing is plain [`Class::Block`], and a
//! repeated name keeps only its first (most derived) position, so override
//! dispatch along the chain cannot run one class twice.

macro_rules! classes {
    ($($name:ident = $java:literal => $tag:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u16)]
        pub enum Class { $($name,)* }
        impl Class {
            pub const ALL: &'static [Class] = &[$(Class::$name,)*];
            pub fn tag(self) -> &'static str { match self { $(Self::$name => $tag,)* } }
            /// The exported Java class name this class was recognised from.
            pub fn java(self) -> &'static str { match self { $(Self::$name => $java,)* } }
            pub fn from_java(name: &str) -> Option<Self> {
                match name {
                    // Mojang spells the wire class `RedStoneWireBlock`
                    // (as with `RedStoneOreBlock` below); bundles exported
                    // before that spelling was corrected here carry the
                    // one-`S` form, so accept it as the same class rather
                    // than dropping the wire's chain to plain `Block`.
                    "RedstoneWireBlock" => Some(Class::RedstoneWire),
                    $($java => Some(Class::$name),)* _ => None
                }
            }
            /// Reverse of [`Class::tag`]: only an exact generated class tag
            /// resolves, so a forged `velors:class/...` id naming no class
            /// is refused rather than expanding to a guessed membership.
            pub fn from_tag(tag: &str) -> Option<Self> {
                match tag { $($tag => Some(Class::$name),)* _ => None }
            }
        }
    };
}

classes! {
    Block = "Block" => "velors:class/block",
    Air = "AirBlock" => "velors:class/air",
    AmethystCluster = "AmethystClusterBlock" => "velors:class/amethyst_cluster",
    Anvil = "AnvilBlock" => "velors:class/anvil",
    AttachedStem = "AttachedStemBlock" => "velors:class/attached_stem",
    Azalea = "AzaleaBlock" => "velors:class/azalea",
    BambooSapling = "BambooSaplingBlock" => "velors:class/bamboo_sapling",
    BambooStalk = "BambooStalkBlock" => "velors:class/bamboo_stalk",
    AbstractBanner = "AbstractBannerBlock" => "velors:class/abstract_banner",
    Banner = "BannerBlock" => "velors:class/banner",
    WallBanner = "WallBannerBlock" => "velors:class/wall_banner",
    Barrel = "BarrelBlock" => "velors:class/barrel",
    BaseCoralPlantType = "BaseCoralPlantTypeBlock" => "velors:class/base_coral_plant_type",
    BaseCoralPlant = "BaseCoralPlantBlock" => "velors:class/base_coral_plant",
    BaseCoralFan = "BaseCoralFanBlock" => "velors:class/base_coral_fan",
    BaseCoralWallFan = "BaseCoralWallFanBlock" => "velors:class/base_coral_wall_fan",
    CoralPlant = "CoralPlantBlock" => "velors:class/coral_plant",
    CoralFan = "CoralFanBlock" => "velors:class/coral_fan",
    CoralWallFan = "CoralWallFanBlock" => "velors:class/coral_wall_fan",
    Coral = "CoralBlock" => "velors:class/coral",
    BaseEntity = "BaseEntityBlock" => "velors:class/base_entity",
    BaseFire = "BaseFireBlock" => "velors:class/base_fire",
    Fire = "FireBlock" => "velors:class/fire",
    SoulFire = "SoulFireBlock" => "velors:class/soul_fire",
    BasePressurePlate = "BasePressurePlateBlock" => "velors:class/base_pressure_plate",
    PressurePlate = "PressurePlateBlock" => "velors:class/pressure_plate",
    WeightedPressurePlate = "WeightedPressurePlateBlock" => "velors:class/weighted_pressure_plate",
    BaseRail = "BaseRailBlock" => "velors:class/base_rail",
    Rail = "RailBlock" => "velors:class/rail",
    PoweredRail = "PoweredRailBlock" => "velors:class/powered_rail",
    DetectorRail = "DetectorRailBlock" => "velors:class/detector_rail",
    BaseTorch = "BaseTorchBlock" => "velors:class/base_torch",
    Torch = "TorchBlock" => "velors:class/torch",
    WallTorch = "WallTorchBlock" => "velors:class/wall_torch",
    RedstoneTorch = "RedstoneTorchBlock" => "velors:class/redstone_torch",
    RedstoneWallTorch = "RedstoneWallTorchBlock" => "velors:class/redstone_wall_torch",
    AbstractBed = "AbstractBedBlock" => "velors:class/abstract_bed",
    Bed = "BedBlock" => "velors:class/bed",
    StrawBed = "StrawBedBlock" => "velors:class/straw_bed",
    Beehive = "BeehiveBlock" => "velors:class/beehive",
    Beetroot = "BeetrootBlock" => "velors:class/beetroot",
    Bell = "BellBlock" => "velors:class/bell",
    BigDripleaf = "BigDripleafBlock" => "velors:class/big_dripleaf",
    BigDripleafStem = "BigDripleafStemBlock" => "velors:class/big_dripleaf_stem",
    BonemealableFeaturePlacer = "BonemealableFeaturePlacerBlock" => "velors:class/bonemealable_feature_placer",
    BubbleColumn = "BubbleColumnBlock" => "velors:class/bubble_column",
    BuddingAmethyst = "BuddingAmethystBlock" => "velors:class/budding_amethyst",
    Bush = "BushBlock" => "velors:class/bush",
    Button = "ButtonBlock" => "velors:class/button",
    Cactus = "CactusBlock" => "velors:class/cactus",
    CactusFlower = "CactusFlowerBlock" => "velors:class/cactus_flower",
    Cake = "CakeBlock" => "velors:class/cake",
    Campfire = "CampfireBlock" => "velors:class/campfire",
    AbstractCandle = "AbstractCandleBlock" => "velors:class/abstract_candle",
    Candle = "CandleBlock" => "velors:class/candle",
    CandleCake = "CandleCakeBlock" => "velors:class/candle_cake",
    Carpet = "CarpetBlock" => "velors:class/carpet",
    WoolCarpet = "WoolCarpetBlock" => "velors:class/wool_carpet",
    MossyCarpet = "MossyCarpetBlock" => "velors:class/mossy_carpet",
    Carrot = "CarrotBlock" => "velors:class/carrot",
    CarvedPumpkin = "CarvedPumpkinBlock" => "velors:class/carved_pumpkin",
    AbstractCauldron = "AbstractCauldronBlock" => "velors:class/abstract_cauldron",
    Cauldron = "CauldronBlock" => "velors:class/cauldron",
    LavaCauldron = "LavaCauldronBlock" => "velors:class/lava_cauldron",
    LayeredCauldron = "LayeredCauldronBlock" => "velors:class/layered_cauldron",
    GrowingPlant = "GrowingPlantBlock" => "velors:class/growing_plant",
    GrowingPlantHead = "GrowingPlantHeadBlock" => "velors:class/growing_plant_head",
    GrowingPlantBody = "GrowingPlantBodyBlock" => "velors:class/growing_plant_body",
    CaveVines = "CaveVinesBlock" => "velors:class/cave_vines",
    CaveVinesPlant = "CaveVinesPlantBlock" => "velors:class/cave_vines_plant",
    Kelp = "KelpBlock" => "velors:class/kelp",
    KelpPlant = "KelpPlantBlock" => "velors:class/kelp_plant",
    TwistingVines = "TwistingVinesBlock" => "velors:class/twisting_vines",
    TwistingVinesPlant = "TwistingVinesPlantBlock" => "velors:class/twisting_vines_plant",
    WeepingVines = "WeepingVinesBlock" => "velors:class/weeping_vines",
    WeepingVinesPlant = "WeepingVinesPlantBlock" => "velors:class/weeping_vines_plant",
    Sign = "SignBlock" => "velors:class/sign",
    StandingSign = "StandingSignBlock" => "velors:class/standing_sign",
    WallSign = "WallSignBlock" => "velors:class/wall_sign",
    CeilingHangingSign = "CeilingHangingSignBlock" => "velors:class/ceiling_hanging_sign",
    WallHangingSign = "WallHangingSignBlock" => "velors:class/wall_hanging_sign",
    RotatedPillar = "RotatedPillarBlock" => "velors:class/rotated_pillar",
    Chain = "ChainBlock" => "velors:class/chain",
    AbstractChest = "AbstractChestBlock" => "velors:class/abstract_chest",
    Chest = "ChestBlock" => "velors:class/chest",
    TrappedChest = "TrappedChestBlock" => "velors:class/trapped_chest",
    CopperChest = "CopperChestBlock" => "velors:class/copper_chest",
    EnderChest = "EnderChestBlock" => "velors:class/ender_chest",
    ChiseledBookShelf = "ChiseledBookShelfBlock" => "velors:class/chiseled_book_shelf",
    ChorusFlower = "ChorusFlowerBlock" => "velors:class/chorus_flower",
    ChorusPlant = "ChorusPlantBlock" => "velors:class/chorus_plant",
    Pipe = "PipeBlock" => "velors:class/pipe",
    Cocoa = "CocoaBlock" => "velors:class/cocoa",
    FallingBlock = "FallingBlock" => "velors:class/falling_block",
    ColoredFalling = "ColoredFallingBlock" => "velors:class/colored_falling",
    Sand = "SandBlock" => "velors:class/sand",
    ConcretePowder = "ConcretePowderBlock" => "velors:class/concrete_powder",
    DragonEgg = "DragonEggBlock" => "velors:class/dragon_egg",
    Comparator = "ComparatorBlock" => "velors:class/comparator",
    Repeater = "RepeaterBlock" => "velors:class/repeater",
    Diode = "DiodeBlock" => "velors:class/diode",
    Composter = "ComposterBlock" => "velors:class/composter",
    CopperBulb = "CopperBulbBlock" => "velors:class/copper_bulb",
    Crafter = "CrafterBlock" => "velors:class/crafter",
    CraftingTable = "CraftingTableBlock" => "velors:class/crafting_table",
    CreakingHeart = "CreakingHeartBlock" => "velors:class/creaking_heart",
    Crop = "CropBlock" => "velors:class/crop",
    CrossCollision = "CrossCollisionBlock" => "velors:class/cross_collision",
    DaylightDetector = "DaylightDetectorBlock" => "velors:class/daylight_detector",
    DecoratedPot = "DecoratedPotBlock" => "velors:class/decorated_pot",
    Directional = "DirectionalBlock" => "velors:class/directional",
    Dispenser = "DispenserBlock" => "velors:class/dispenser",
    Dropper = "DropperBlock" => "velors:class/dropper",
    Door = "DoorBlock" => "velors:class/door",
    DoublePlant = "DoublePlantBlock" => "velors:class/double_plant",
    DriedGhast = "DriedGhastBlock" => "velors:class/dried_ghast",
    DropExperience = "DropExperienceBlock" => "velors:class/drop_experience",
    DryVegetation = "DryVegetationBlock" => "velors:class/dry_vegetation",
    ShortDryGrass = "ShortDryGrassBlock" => "velors:class/short_dry_grass",
    TallDryGrass = "TallDryGrassBlock" => "velors:class/tall_dry_grass",
    EndPortalFrame = "EndPortalFrameBlock" => "velors:class/end_portal_frame",
    Rod = "RodBlock" => "velors:class/rod",
    EndRod = "EndRodBlock" => "velors:class/end_rod",
    LightningRod = "LightningRodBlock" => "velors:class/lightning_rod",
    Flower = "FlowerBlock" => "velors:class/flower",
    Eyeblossom = "EyeblossomBlock" => "velors:class/eyeblossom",
    WitherRose = "WitherRoseBlock" => "velors:class/wither_rose",
    FaceAttachedVelorstalDirectional = "FaceAttachedHorizontalDirectionalBlock" => "velors:class/face_attached_velorstal_directional",
    Farmland = "FarmlandBlock" => "velors:class/farmland",
    Fence = "FenceBlock" => "velors:class/fence",
    FenceGate = "FenceGateBlock" => "velors:class/fence_gate",
    FireflyBush = "FireflyBushBlock" => "velors:class/firefly_bush",
    FlowerBed = "FlowerBedBlock" => "velors:class/flower_bed",
    FlowerPot = "FlowerPotBlock" => "velors:class/flower_pot",
    Frogspawn = "FrogspawnBlock" => "velors:class/frogspawn",
    Ice = "IceBlock" => "velors:class/ice",
    FrostedIce = "FrostedIceBlock" => "velors:class/frosted_ice",
    AbstractFurnace = "AbstractFurnaceBlock" => "velors:class/abstract_furnace",
    GlazedTerracotta = "GlazedTerracottaBlock" => "velors:class/glazed_terracotta",
    Multiface = "MultifaceBlock" => "velors:class/multiface",
    MultifaceSpreadeable = "MultifaceSpreadeableBlock" => "velors:class/multiface_spreadeable",
    GlowLichen = "GlowLichenBlock" => "velors:class/glow_lichen",
    SculkVein = "SculkVeinBlock" => "velors:class/sculk_vein",
    Snowy = "SnowyBlock" => "velors:class/snowy",
    SpreadingSnowy = "SpreadingSnowyBlock" => "velors:class/spreading_snowy",
    Grass = "GrassBlock" => "velors:class/grass",
    Mycelium = "MyceliumBlock" => "velors:class/mycelium",
    Grindstone = "GrindstoneBlock" => "velors:class/grindstone",
    HalfTransparent = "HalfTransparentBlock" => "velors:class/half_transparent",
    HangingMoss = "HangingMossBlock" => "velors:class/hanging_moss",
    HangingRoots = "HangingRootsBlock" => "velors:class/hanging_roots",
    Hay = "HayBlock" => "velors:class/hay",
    Hopper = "HopperBlock" => "velors:class/hopper",
    VelorstalDirectional = "HorizontalDirectionalBlock" => "velors:class/velorstal_directional",
    HugeMushroom = "HugeMushroomBlock" => "velors:class/huge_mushroom",
    Infested = "InfestedBlock" => "velors:class/infested",
    InfestedRotatedPillar = "InfestedRotatedPillarBlock" => "velors:class/infested_rotated_pillar",
    IronBars = "IronBarsBlock" => "velors:class/iron_bars",
    StainedGlassPane = "StainedGlassPaneBlock" => "velors:class/stained_glass_pane",
    Jukebox = "JukeboxBlock" => "velors:class/jukebox",
    Ladder = "LadderBlock" => "velors:class/ladder",
    Lantern = "LanternBlock" => "velors:class/lantern",
    LeafLitter = "LeafLitterBlock" => "velors:class/leaf_litter",
    Leaves = "LeavesBlock" => "velors:class/leaves",
    MangroveLeaves = "MangroveLeavesBlock" => "velors:class/mangrove_leaves",
    Lectern = "LecternBlock" => "velors:class/lectern",
    Lever = "LeverBlock" => "velors:class/lever",
    Light = "LightBlock" => "velors:class/light",
    LilyPad = "LilyPadBlock" => "velors:class/lily_pad",
    Liquid = "LiquidBlock" => "velors:class/liquid",
    Loom = "LoomBlock" => "velors:class/loom",
    Magma = "MagmaBlock" => "velors:class/magma",
    MangrovePropagule = "MangrovePropaguleBlock" => "velors:class/mangrove_propagule",
    MangroveRoots = "MangroveRootsBlock" => "velors:class/mangrove_roots",
    MovingPiston = "MovingPistonBlock" => "velors:class/moving_piston",
    Mud = "MudBlock" => "velors:class/mud",
    Mushroom = "MushroomBlock" => "velors:class/mushroom",
    NetherFungus = "NetherFungusBlock" => "velors:class/nether_fungus",
    NetherPortal = "NetherPortalBlock" => "velors:class/nether_portal",
    NetherRoots = "NetherRootsBlock" => "velors:class/nether_roots",
    NetherSprouts = "NetherSproutsBlock" => "velors:class/nether_sprouts",
    NetherWart = "NetherWartBlock" => "velors:class/nether_wart",
    Note = "NoteBlock" => "velors:class/note",
    Nylium = "NyliumBlock" => "velors:class/nylium",
    Observer = "ObserverBlock" => "velors:class/observer",
    Path = "PathBlock" => "velors:class/path",
    AbstractSkull = "AbstractSkullBlock" => "velors:class/abstract_skull",
    Skull = "SkullBlock" => "velors:class/skull",
    WallSkull = "WallSkullBlock" => "velors:class/wall_skull",
    PistonBase = "PistonBaseBlock" => "velors:class/piston_base",
    PistonHead = "PistonHeadBlock" => "velors:class/piston_head",
    PitcherCrop = "PitcherCropBlock" => "velors:class/pitcher_crop",
    Speleothem = "SpeleothemBlock" => "velors:class/speleothem",
    PointedDripstone = "PointedDripstoneBlock" => "velors:class/pointed_dripstone",
    SulfurSpike = "SulfurSpikeBlock" => "velors:class/sulfur_spike",
    Potato = "PotatoBlock" => "velors:class/potato",
    PowderSnow = "PowderSnowBlock" => "velors:class/powder_snow",
    Powered = "PoweredBlock" => "velors:class/powered",
    Pumpkin = "PumpkinBlock" => "velors:class/pumpkin",
    RedStoneOre = "RedStoneOreBlock" => "velors:class/red_stone_ore",
    RedstoneLamp = "RedstoneLampBlock" => "velors:class/redstone_lamp",
    RedstoneWire = "RedStoneWireBlock" => "velors:class/redstone_wire",
    RespawnAnchor = "RespawnAnchorBlock" => "velors:class/respawn_anchor",
    RootedDirt = "RootedDirtBlock" => "velors:class/rooted_dirt",
    Sapling = "SaplingBlock" => "velors:class/sapling",
    Scaffolding = "ScaffoldingBlock" => "velors:class/scaffolding",
    SculkSensor = "SculkSensorBlock" => "velors:class/sculk_sensor",
    CalibratedSculkSensor = "CalibratedSculkSensorBlock" => "velors:class/calibrated_sculk_sensor",
    SculkShrieker = "SculkShriekerBlock" => "velors:class/sculk_shrieker",
    SeaPickle = "SeaPickleBlock" => "velors:class/sea_pickle",
    Seagrass = "SeagrassBlock" => "velors:class/seagrass",
    Shelf = "ShelfBlock" => "velors:class/shelf",
    ShelfMushroom = "ShelfMushroomBlock" => "velors:class/shelf_mushroom",
    ShulkerBox = "ShulkerBoxBlock" => "velors:class/shulker_box",
    Slab = "SlabBlock" => "velors:class/slab",
    SmallDripleaf = "SmallDripleafBlock" => "velors:class/small_dripleaf",
    SnifferEgg = "SnifferEggBlock" => "velors:class/sniffer_egg",
    SnowLayer = "SnowLayerBlock" => "velors:class/snow_layer",
    SoulSand = "SoulSandBlock" => "velors:class/soul_sand",
    Sponge = "SpongeBlock" => "velors:class/sponge",
    WetSponge = "WetSpongeBlock" => "velors:class/wet_sponge",
    SporeBlossom = "SporeBlossomBlock" => "velors:class/spore_blossom",
    Stair = "StairBlock" => "velors:class/stair",
    Stem = "StemBlock" => "velors:class/stem",
    Stonecutter = "StonecutterBlock" => "velors:class/stonecutter",
    SugarCane = "SugarCaneBlock" => "velors:class/sugar_cane",
    SweetBerryBush = "SweetBerryBushBlock" => "velors:class/sweet_berry_bush",
    TallFlower = "TallFlowerBlock" => "velors:class/tall_flower",
    TallGrass = "TallGrassBlock" => "velors:class/tall_grass",
    TallSeagrass = "TallSeagrassBlock" => "velors:class/tall_seagrass",
    Target = "TargetBlock" => "velors:class/target",
    Tnt = "TntBlock" => "velors:class/tnt",
    TorchflowerCrop = "TorchflowerCropBlock" => "velors:class/torchflower_crop",
    TrapDoor = "TrapDoorBlock" => "velors:class/trap_door",
    TripWire = "TripWireBlock" => "velors:class/trip_wire",
    TripWireHook = "TripWireHookBlock" => "velors:class/trip_wire_hook",
    TurtleEgg = "TurtleEggBlock" => "velors:class/turtle_egg",
    Vegetation = "VegetationBlock" => "velors:class/vegetation",
    Vine = "VineBlock" => "velors:class/vine",
    Wall = "WallBlock" => "velors:class/wall",
    WaterloggedTransparent = "WaterloggedTransparentBlock" => "velors:class/waterlogged_transparent",
    WeatheringCopperFull = "WeatheringCopperFullBlock" => "velors:class/weathering_copper_full",
    Web = "WebBlock" => "velors:class/web",
    CopperGolemStatue = "CopperGolemStatueBlock" => "velors:class/copper_golem_statue",
    Beacon = "BeaconBlock" => "velors:class/beacon",
    BrewingStand = "BrewingStandBlock" => "velors:class/brewing_stand",
    Brushable = "BrushableBlock" => "velors:class/brushable",
    Conduit = "ConduitBlock" => "velors:class/conduit",
    EnchantingTable = "EnchantingTableBlock" => "velors:class/enchanting_table",
    EndGateway = "EndGatewayBlock" => "velors:class/end_gateway",
    EndPortal = "EndPortalBlock" => "velors:class/end_portal",
    Spawner = "SpawnerBlock" => "velors:class/spawner",
    TrialSpawner = "TrialSpawnerBlock" => "velors:class/trial_spawner",
    Vault = "VaultBlock" => "velors:class/vault",
    Barrier = "BarrierBlock" => "velors:class/barrier",
    StructureVoid = "StructureVoidBlock" => "velors:class/structure_void",
    Command = "CommandBlock" => "velors:class/command",
    Structure = "StructureBlock" => "velors:class/structure",
    Jigsaw = "JigsawBlock" => "velors:class/jigsaw",
    TestBlock = "TestBlock" => "velors:class/test_block",
    TestInstanceBlock = "TestInstanceBlock" => "velors:class/test_instance_block",
    SmithingTable = "SmithingTableBlock" => "velors:class/smithing_table",
    CartographyTable = "CartographyTableBlock" => "velors:class/cartography_table",
    Netherrack = "NetherrackBlock" => "velors:class/netherrack",
    Sculk = "SculkBlock" => "velors:class/sculk",
    SculkCatalyst = "SculkCatalystBlock" => "velors:class/sculk_catalyst",
    PotentSulfur = "PotentSulfurBlock" => "velors:class/potent_sulfur",
    Honey = "HoneyBlock" => "velors:class/honey",
    Slime = "SlimeBlock" => "velors:class/slime",
    HeavyCore = "HeavyCoreBlock" => "velors:class/heavy_core",
    CryingObsidian = "CryingObsidianBlock" => "velors:class/crying_obsidian",
    // Appended, not inserted beside the other signs: class indices are
    // stored in the behaviour snapshot cache, so existing indices must not
    // move. `HangingSignBlock` is the shared parent of the ceiling/wall
    // hanging signs in every exported and name-known chain; without it
    // those chains silently lost their middle link.
    HangingSign = "HangingSignBlock" => "velors:class/hanging_sign",
}

/// Java interfaces Velors's port consults through `instanceof`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Interface {
    SimpleWaterlogged,
    LiquidBlockContainer,
    BucketPickup,
    Bonemealable,
    Fallable,
    Entity,
    WeatheringCopper,
    CaveVines,
}
impl Interface {
    pub const ALL: &'static [Interface] = &[
        Self::SimpleWaterlogged,
        Self::LiquidBlockContainer,
        Self::BucketPickup,
        Self::Bonemealable,
        Self::Fallable,
        Self::Entity,
        Self::WeatheringCopper,
        Self::CaveVines,
    ];
    pub fn from_java(name: &str) -> Option<Self> {
        Some(match name {
            "SimpleWaterloggedBlock" => Self::SimpleWaterlogged,
            "LiquidBlockContainer" => Self::LiquidBlockContainer,
            "BucketPickup" => Self::BucketPickup,
            "BonemealableBlock" => Self::Bonemealable,
            "Fallable" => Self::Fallable,
            "EntityBlock" => Self::Entity,
            "WeatheringCopper" => Self::WeatheringCopper,
            "CaveVines" => Self::CaveVines,
            _ => return None,
        })
    }
    pub const fn mask(self) -> u16 {
        1 << self as u8
    }
    /// The interface mask for one block's exported interface names:
    /// recognised names set their bit, anything else is skipped.
    pub fn mask_from_java<'a>(names: impl IntoIterator<Item = &'a str>) -> u16 {
        names
            .into_iter()
            .filter_map(Self::from_java)
            .fold(0, |mask, interface| mask | interface.mask())
    }
}

/// Set of recognised classes in one block's chain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassSet([u64; 5]);
impl ClassSet {
    pub fn insert(&mut self, class: Class) {
        let i = class as usize;
        self.0[i / 64] |= 1 << (i % 64);
    }
    pub fn contains(self, class: Class) -> bool {
        let i = class as usize;
        self.0[i / 64] & (1 << (i % 64)) != 0
    }
    pub fn len(self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }
    pub fn is_empty(self) -> bool {
        self.0.iter().all(|&word| word == 0)
    }
}

/// Resolve one block's class chain (most derived first) into its primary
/// class, recognised chain and class set: the one derivation every loader
/// shares, whether it holds Java names or the snapshot cache's class
/// indices. A repeated class keeps only its first position, so a cache
/// payload carrying a class twice cannot make override dispatch along the
/// chain run that class twice; an empty chain is plain [`Class::Block`]
/// with an empty chain and set, exactly as the loaders answered before
/// this owner existed.
pub fn resolve_chain(
    chain: impl IntoIterator<Item = Class>,
) -> (Class, Vec<Class>, ClassSet) {
    let mut resolved: Vec<Class> = Vec::new();
    let mut classes = ClassSet::default();
    for class in chain {
        if !classes.contains(class) {
            classes.insert(class);
            resolved.push(class);
        }
    }
    let primary = resolved.first().copied().unwrap_or(Class::Block);
    (primary, resolved, classes)
}

/// [`resolve_chain`] over one block's exported Java class names:
/// unrecognised names are skipped, never guessed.
pub fn resolve_java_chain<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> (Class, Vec<Class>, ClassSet) {
    resolve_chain(names.into_iter().filter_map(Class::from_java))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_and_tag_names_round_trip_uniquely() {
        for (index, &class) in Class::ALL.iter().enumerate() {
            assert_eq!(class as usize, index);
            assert_eq!(Class::from_java(class.java()), Some(class));
            assert_eq!(Class::from_tag(class.tag()), Some(class));
        }
        // A forged or malformed class tag names no class.
        assert_eq!(Class::from_tag("velors:class/nonexistent"), None);
        assert_eq!(Class::from_tag("#velors:class/leaves"), None);
        assert_eq!(Class::from_java("leaves"), None);
    }

    #[test]
    fn chain_resolution_keeps_order_and_drops_unknowns_and_repeats() {
        // The name-known hanging-sign chain velors-items synthesizes for
        // Bedrock signs, middle link included.
        let (primary, chain, classes) = resolve_java_chain([
            "WallHangingSignBlock",
            "HangingSignBlock",
            "SignBlock",
            "BaseEntityBlock",
            "Block",
        ]);
        assert_eq!(primary, Class::WallHangingSign);
        assert_eq!(
            chain,
            [
                Class::WallHangingSign,
                Class::HangingSign,
                Class::Sign,
                Class::BaseEntity,
                Class::Block,
            ]
        );
        assert_eq!(classes.len(), chain.len());
        assert!(classes.contains(Class::HangingSign));
        assert!(classes.contains(Class::Sign));
        assert!(!classes.contains(Class::StandingSign));

        // Unknown names never guess a class, and a repeat cannot make
        // override dispatch run one class twice.
        let (primary, chain, classes) =
            resolve_java_chain(["ModdedBlock", "LeavesBlock", "LeavesBlock", "Block"]);
        assert_eq!(primary, Class::Leaves);
        assert_eq!(chain, [Class::Leaves, Class::Block]);
        assert_eq!(classes.len(), chain.len());
        assert!(classes.contains(Class::Leaves));
        assert!(classes.contains(Class::Block));

        // The snapshot cache holds class indices, not Java names: the
        // same owner resolves them, so a repeated index in the payload
        // cannot dispatch one class twice either.
        let (primary, chain, classes) = resolve_chain([
            Class::Leaves,
            Class::Leaves,
            Class::Block,
            Class::Leaves,
        ]);
        assert_eq!(primary, Class::Leaves);
        assert_eq!(chain, [Class::Leaves, Class::Block]);
        assert_eq!(classes.len(), chain.len());

        // Nothing recognised: plain Block, empty chain and set.
        let (primary, chain, classes) = resolve_java_chain(["ModdedBlock"]);
        assert_eq!(primary, Class::Block);
        assert!(chain.is_empty());
        assert!(classes.is_empty());
        let (primary, chain, _) = resolve_java_chain([]);
        assert_eq!(primary, Class::Block);
        assert!(chain.is_empty());
    }

    #[test]
    fn redstone_wire_resolves_under_mojang_spelling() {
        // The exported chain names Mojang's `RedStoneWireBlock`; the
        // one-`S` spelling this list once carried must not be the only
        // form recognised, or the wire resolves to plain `Block` and
        // every `Class::RedstoneWire` dispatch is dead. Older bundles
        // carrying that spelling still resolve to the same class.
        assert_eq!(Class::RedstoneWire.java(), "RedStoneWireBlock");
        assert_eq!(
            Class::from_java("RedStoneWireBlock"),
            Some(Class::RedstoneWire)
        );
        assert_eq!(
            Class::from_java("RedstoneWireBlock"),
            Some(Class::RedstoneWire)
        );
        let (primary, chain, classes) =
            resolve_java_chain(["RedStoneWireBlock", "Block"]);
        assert_eq!(primary, Class::RedstoneWire);
        assert_eq!(chain, [Class::RedstoneWire, Class::Block]);
        assert!(classes.contains(Class::RedstoneWire));
    }

    #[test]
    fn interface_mask_skips_unknown_names() {
        let mask = Interface::mask_from_java([
            "SimpleWaterloggedBlock",
            "BucketPickup",
            "ModdedInterface",
            "BucketPickup",
        ]);
        assert_eq!(
            mask,
            Interface::SimpleWaterlogged.mask() | Interface::BucketPickup.mask()
        );
        assert_eq!(Interface::mask_from_java([]), 0);
        for &interface in Interface::ALL {
            assert_eq!(interface.mask().count_ones(), 1);
        }
    }
}
