//! Vanilla block classes recognised by Horizon's behaviour port.
//!
//! Each block's exported class chain (most derived first) is matched against
//! this list: `class` is the most derived recognised class (it selects the
//! ported overrides), and `instance_of` answers Java `instanceof` checks such
//! as `state.getBlock() instanceof LeavesBlock` for any recognised ancestor.
//!
//! Bedrock harmonization: Bedrock has no block classes, so the Java chain
//! stays the identity the port dispatches on wherever it is known (the
//! prepared behaviour bundle, the name-known snapshot chains in
//! horizon-items, and the recipe class-tag families); this module is the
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
            /// resolves, so a forged `horizon:class/...` id naming no class
            /// is refused rather than expanding to a guessed membership.
            pub fn from_tag(tag: &str) -> Option<Self> {
                match tag { $($tag => Some(Class::$name),)* _ => None }
            }
        }
    };
}

classes! {
    Block = "Block" => "horizon:class/block",
    Air = "AirBlock" => "horizon:class/air",
    AmethystCluster = "AmethystClusterBlock" => "horizon:class/amethyst_cluster",
    Anvil = "AnvilBlock" => "horizon:class/anvil",
    AttachedStem = "AttachedStemBlock" => "horizon:class/attached_stem",
    Azalea = "AzaleaBlock" => "horizon:class/azalea",
    BambooSapling = "BambooSaplingBlock" => "horizon:class/bamboo_sapling",
    BambooStalk = "BambooStalkBlock" => "horizon:class/bamboo_stalk",
    AbstractBanner = "AbstractBannerBlock" => "horizon:class/abstract_banner",
    Banner = "BannerBlock" => "horizon:class/banner",
    WallBanner = "WallBannerBlock" => "horizon:class/wall_banner",
    Barrel = "BarrelBlock" => "horizon:class/barrel",
    BaseCoralPlantType = "BaseCoralPlantTypeBlock" => "horizon:class/base_coral_plant_type",
    BaseCoralPlant = "BaseCoralPlantBlock" => "horizon:class/base_coral_plant",
    BaseCoralFan = "BaseCoralFanBlock" => "horizon:class/base_coral_fan",
    BaseCoralWallFan = "BaseCoralWallFanBlock" => "horizon:class/base_coral_wall_fan",
    CoralPlant = "CoralPlantBlock" => "horizon:class/coral_plant",
    CoralFan = "CoralFanBlock" => "horizon:class/coral_fan",
    CoralWallFan = "CoralWallFanBlock" => "horizon:class/coral_wall_fan",
    Coral = "CoralBlock" => "horizon:class/coral",
    BaseEntity = "BaseEntityBlock" => "horizon:class/base_entity",
    BaseFire = "BaseFireBlock" => "horizon:class/base_fire",
    Fire = "FireBlock" => "horizon:class/fire",
    SoulFire = "SoulFireBlock" => "horizon:class/soul_fire",
    BasePressurePlate = "BasePressurePlateBlock" => "horizon:class/base_pressure_plate",
    PressurePlate = "PressurePlateBlock" => "horizon:class/pressure_plate",
    WeightedPressurePlate = "WeightedPressurePlateBlock" => "horizon:class/weighted_pressure_plate",
    BaseRail = "BaseRailBlock" => "horizon:class/base_rail",
    Rail = "RailBlock" => "horizon:class/rail",
    PoweredRail = "PoweredRailBlock" => "horizon:class/powered_rail",
    DetectorRail = "DetectorRailBlock" => "horizon:class/detector_rail",
    BaseTorch = "BaseTorchBlock" => "horizon:class/base_torch",
    Torch = "TorchBlock" => "horizon:class/torch",
    WallTorch = "WallTorchBlock" => "horizon:class/wall_torch",
    RedstoneTorch = "RedstoneTorchBlock" => "horizon:class/redstone_torch",
    RedstoneWallTorch = "RedstoneWallTorchBlock" => "horizon:class/redstone_wall_torch",
    AbstractBed = "AbstractBedBlock" => "horizon:class/abstract_bed",
    Bed = "BedBlock" => "horizon:class/bed",
    StrawBed = "StrawBedBlock" => "horizon:class/straw_bed",
    Beehive = "BeehiveBlock" => "horizon:class/beehive",
    Beetroot = "BeetrootBlock" => "horizon:class/beetroot",
    Bell = "BellBlock" => "horizon:class/bell",
    BigDripleaf = "BigDripleafBlock" => "horizon:class/big_dripleaf",
    BigDripleafStem = "BigDripleafStemBlock" => "horizon:class/big_dripleaf_stem",
    BonemealableFeaturePlacer = "BonemealableFeaturePlacerBlock" => "horizon:class/bonemealable_feature_placer",
    BubbleColumn = "BubbleColumnBlock" => "horizon:class/bubble_column",
    BuddingAmethyst = "BuddingAmethystBlock" => "horizon:class/budding_amethyst",
    Bush = "BushBlock" => "horizon:class/bush",
    Button = "ButtonBlock" => "horizon:class/button",
    Cactus = "CactusBlock" => "horizon:class/cactus",
    CactusFlower = "CactusFlowerBlock" => "horizon:class/cactus_flower",
    Cake = "CakeBlock" => "horizon:class/cake",
    Campfire = "CampfireBlock" => "horizon:class/campfire",
    AbstractCandle = "AbstractCandleBlock" => "horizon:class/abstract_candle",
    Candle = "CandleBlock" => "horizon:class/candle",
    CandleCake = "CandleCakeBlock" => "horizon:class/candle_cake",
    Carpet = "CarpetBlock" => "horizon:class/carpet",
    WoolCarpet = "WoolCarpetBlock" => "horizon:class/wool_carpet",
    MossyCarpet = "MossyCarpetBlock" => "horizon:class/mossy_carpet",
    Carrot = "CarrotBlock" => "horizon:class/carrot",
    CarvedPumpkin = "CarvedPumpkinBlock" => "horizon:class/carved_pumpkin",
    AbstractCauldron = "AbstractCauldronBlock" => "horizon:class/abstract_cauldron",
    Cauldron = "CauldronBlock" => "horizon:class/cauldron",
    LavaCauldron = "LavaCauldronBlock" => "horizon:class/lava_cauldron",
    LayeredCauldron = "LayeredCauldronBlock" => "horizon:class/layered_cauldron",
    GrowingPlant = "GrowingPlantBlock" => "horizon:class/growing_plant",
    GrowingPlantHead = "GrowingPlantHeadBlock" => "horizon:class/growing_plant_head",
    GrowingPlantBody = "GrowingPlantBodyBlock" => "horizon:class/growing_plant_body",
    CaveVines = "CaveVinesBlock" => "horizon:class/cave_vines",
    CaveVinesPlant = "CaveVinesPlantBlock" => "horizon:class/cave_vines_plant",
    Kelp = "KelpBlock" => "horizon:class/kelp",
    KelpPlant = "KelpPlantBlock" => "horizon:class/kelp_plant",
    TwistingVines = "TwistingVinesBlock" => "horizon:class/twisting_vines",
    TwistingVinesPlant = "TwistingVinesPlantBlock" => "horizon:class/twisting_vines_plant",
    WeepingVines = "WeepingVinesBlock" => "horizon:class/weeping_vines",
    WeepingVinesPlant = "WeepingVinesPlantBlock" => "horizon:class/weeping_vines_plant",
    Sign = "SignBlock" => "horizon:class/sign",
    StandingSign = "StandingSignBlock" => "horizon:class/standing_sign",
    WallSign = "WallSignBlock" => "horizon:class/wall_sign",
    CeilingHangingSign = "CeilingHangingSignBlock" => "horizon:class/ceiling_hanging_sign",
    WallHangingSign = "WallHangingSignBlock" => "horizon:class/wall_hanging_sign",
    RotatedPillar = "RotatedPillarBlock" => "horizon:class/rotated_pillar",
    Chain = "ChainBlock" => "horizon:class/chain",
    AbstractChest = "AbstractChestBlock" => "horizon:class/abstract_chest",
    Chest = "ChestBlock" => "horizon:class/chest",
    TrappedChest = "TrappedChestBlock" => "horizon:class/trapped_chest",
    CopperChest = "CopperChestBlock" => "horizon:class/copper_chest",
    EnderChest = "EnderChestBlock" => "horizon:class/ender_chest",
    ChiseledBookShelf = "ChiseledBookShelfBlock" => "horizon:class/chiseled_book_shelf",
    ChorusFlower = "ChorusFlowerBlock" => "horizon:class/chorus_flower",
    ChorusPlant = "ChorusPlantBlock" => "horizon:class/chorus_plant",
    Pipe = "PipeBlock" => "horizon:class/pipe",
    Cocoa = "CocoaBlock" => "horizon:class/cocoa",
    FallingBlock = "FallingBlock" => "horizon:class/falling_block",
    ColoredFalling = "ColoredFallingBlock" => "horizon:class/colored_falling",
    Sand = "SandBlock" => "horizon:class/sand",
    ConcretePowder = "ConcretePowderBlock" => "horizon:class/concrete_powder",
    DragonEgg = "DragonEggBlock" => "horizon:class/dragon_egg",
    Comparator = "ComparatorBlock" => "horizon:class/comparator",
    Repeater = "RepeaterBlock" => "horizon:class/repeater",
    Diode = "DiodeBlock" => "horizon:class/diode",
    Composter = "ComposterBlock" => "horizon:class/composter",
    CopperBulb = "CopperBulbBlock" => "horizon:class/copper_bulb",
    Crafter = "CrafterBlock" => "horizon:class/crafter",
    CraftingTable = "CraftingTableBlock" => "horizon:class/crafting_table",
    CreakingHeart = "CreakingHeartBlock" => "horizon:class/creaking_heart",
    Crop = "CropBlock" => "horizon:class/crop",
    CrossCollision = "CrossCollisionBlock" => "horizon:class/cross_collision",
    DaylightDetector = "DaylightDetectorBlock" => "horizon:class/daylight_detector",
    DecoratedPot = "DecoratedPotBlock" => "horizon:class/decorated_pot",
    Directional = "DirectionalBlock" => "horizon:class/directional",
    Dispenser = "DispenserBlock" => "horizon:class/dispenser",
    Dropper = "DropperBlock" => "horizon:class/dropper",
    Door = "DoorBlock" => "horizon:class/door",
    DoublePlant = "DoublePlantBlock" => "horizon:class/double_plant",
    DriedGhast = "DriedGhastBlock" => "horizon:class/dried_ghast",
    DropExperience = "DropExperienceBlock" => "horizon:class/drop_experience",
    DryVegetation = "DryVegetationBlock" => "horizon:class/dry_vegetation",
    ShortDryGrass = "ShortDryGrassBlock" => "horizon:class/short_dry_grass",
    TallDryGrass = "TallDryGrassBlock" => "horizon:class/tall_dry_grass",
    EndPortalFrame = "EndPortalFrameBlock" => "horizon:class/end_portal_frame",
    Rod = "RodBlock" => "horizon:class/rod",
    EndRod = "EndRodBlock" => "horizon:class/end_rod",
    LightningRod = "LightningRodBlock" => "horizon:class/lightning_rod",
    Flower = "FlowerBlock" => "horizon:class/flower",
    Eyeblossom = "EyeblossomBlock" => "horizon:class/eyeblossom",
    WitherRose = "WitherRoseBlock" => "horizon:class/wither_rose",
    FaceAttachedHorizontalDirectional = "FaceAttachedHorizontalDirectionalBlock" => "horizon:class/face_attached_horizontal_directional",
    Farmland = "FarmlandBlock" => "horizon:class/farmland",
    Fence = "FenceBlock" => "horizon:class/fence",
    FenceGate = "FenceGateBlock" => "horizon:class/fence_gate",
    FireflyBush = "FireflyBushBlock" => "horizon:class/firefly_bush",
    FlowerBed = "FlowerBedBlock" => "horizon:class/flower_bed",
    FlowerPot = "FlowerPotBlock" => "horizon:class/flower_pot",
    Frogspawn = "FrogspawnBlock" => "horizon:class/frogspawn",
    Ice = "IceBlock" => "horizon:class/ice",
    FrostedIce = "FrostedIceBlock" => "horizon:class/frosted_ice",
    AbstractFurnace = "AbstractFurnaceBlock" => "horizon:class/abstract_furnace",
    GlazedTerracotta = "GlazedTerracottaBlock" => "horizon:class/glazed_terracotta",
    Multiface = "MultifaceBlock" => "horizon:class/multiface",
    MultifaceSpreadeable = "MultifaceSpreadeableBlock" => "horizon:class/multiface_spreadeable",
    GlowLichen = "GlowLichenBlock" => "horizon:class/glow_lichen",
    SculkVein = "SculkVeinBlock" => "horizon:class/sculk_vein",
    Snowy = "SnowyBlock" => "horizon:class/snowy",
    SpreadingSnowy = "SpreadingSnowyBlock" => "horizon:class/spreading_snowy",
    Grass = "GrassBlock" => "horizon:class/grass",
    Mycelium = "MyceliumBlock" => "horizon:class/mycelium",
    Grindstone = "GrindstoneBlock" => "horizon:class/grindstone",
    HalfTransparent = "HalfTransparentBlock" => "horizon:class/half_transparent",
    HangingMoss = "HangingMossBlock" => "horizon:class/hanging_moss",
    HangingRoots = "HangingRootsBlock" => "horizon:class/hanging_roots",
    Hay = "HayBlock" => "horizon:class/hay",
    Hopper = "HopperBlock" => "horizon:class/hopper",
    HorizontalDirectional = "HorizontalDirectionalBlock" => "horizon:class/horizontal_directional",
    HugeMushroom = "HugeMushroomBlock" => "horizon:class/huge_mushroom",
    Infested = "InfestedBlock" => "horizon:class/infested",
    InfestedRotatedPillar = "InfestedRotatedPillarBlock" => "horizon:class/infested_rotated_pillar",
    IronBars = "IronBarsBlock" => "horizon:class/iron_bars",
    StainedGlassPane = "StainedGlassPaneBlock" => "horizon:class/stained_glass_pane",
    Jukebox = "JukeboxBlock" => "horizon:class/jukebox",
    Ladder = "LadderBlock" => "horizon:class/ladder",
    Lantern = "LanternBlock" => "horizon:class/lantern",
    LeafLitter = "LeafLitterBlock" => "horizon:class/leaf_litter",
    Leaves = "LeavesBlock" => "horizon:class/leaves",
    MangroveLeaves = "MangroveLeavesBlock" => "horizon:class/mangrove_leaves",
    Lectern = "LecternBlock" => "horizon:class/lectern",
    Lever = "LeverBlock" => "horizon:class/lever",
    Light = "LightBlock" => "horizon:class/light",
    LilyPad = "LilyPadBlock" => "horizon:class/lily_pad",
    Liquid = "LiquidBlock" => "horizon:class/liquid",
    Loom = "LoomBlock" => "horizon:class/loom",
    Magma = "MagmaBlock" => "horizon:class/magma",
    MangrovePropagule = "MangrovePropaguleBlock" => "horizon:class/mangrove_propagule",
    MangroveRoots = "MangroveRootsBlock" => "horizon:class/mangrove_roots",
    MovingPiston = "MovingPistonBlock" => "horizon:class/moving_piston",
    Mud = "MudBlock" => "horizon:class/mud",
    Mushroom = "MushroomBlock" => "horizon:class/mushroom",
    NetherFungus = "NetherFungusBlock" => "horizon:class/nether_fungus",
    NetherPortal = "NetherPortalBlock" => "horizon:class/nether_portal",
    NetherRoots = "NetherRootsBlock" => "horizon:class/nether_roots",
    NetherSprouts = "NetherSproutsBlock" => "horizon:class/nether_sprouts",
    NetherWart = "NetherWartBlock" => "horizon:class/nether_wart",
    Note = "NoteBlock" => "horizon:class/note",
    Nylium = "NyliumBlock" => "horizon:class/nylium",
    Observer = "ObserverBlock" => "horizon:class/observer",
    Path = "PathBlock" => "horizon:class/path",
    AbstractSkull = "AbstractSkullBlock" => "horizon:class/abstract_skull",
    Skull = "SkullBlock" => "horizon:class/skull",
    WallSkull = "WallSkullBlock" => "horizon:class/wall_skull",
    PistonBase = "PistonBaseBlock" => "horizon:class/piston_base",
    PistonHead = "PistonHeadBlock" => "horizon:class/piston_head",
    PitcherCrop = "PitcherCropBlock" => "horizon:class/pitcher_crop",
    Speleothem = "SpeleothemBlock" => "horizon:class/speleothem",
    PointedDripstone = "PointedDripstoneBlock" => "horizon:class/pointed_dripstone",
    SulfurSpike = "SulfurSpikeBlock" => "horizon:class/sulfur_spike",
    Potato = "PotatoBlock" => "horizon:class/potato",
    PowderSnow = "PowderSnowBlock" => "horizon:class/powder_snow",
    Powered = "PoweredBlock" => "horizon:class/powered",
    Pumpkin = "PumpkinBlock" => "horizon:class/pumpkin",
    RedStoneOre = "RedStoneOreBlock" => "horizon:class/red_stone_ore",
    RedstoneLamp = "RedstoneLampBlock" => "horizon:class/redstone_lamp",
    RedstoneWire = "RedStoneWireBlock" => "horizon:class/redstone_wire",
    RespawnAnchor = "RespawnAnchorBlock" => "horizon:class/respawn_anchor",
    RootedDirt = "RootedDirtBlock" => "horizon:class/rooted_dirt",
    Sapling = "SaplingBlock" => "horizon:class/sapling",
    Scaffolding = "ScaffoldingBlock" => "horizon:class/scaffolding",
    SculkSensor = "SculkSensorBlock" => "horizon:class/sculk_sensor",
    CalibratedSculkSensor = "CalibratedSculkSensorBlock" => "horizon:class/calibrated_sculk_sensor",
    SculkShrieker = "SculkShriekerBlock" => "horizon:class/sculk_shrieker",
    SeaPickle = "SeaPickleBlock" => "horizon:class/sea_pickle",
    Seagrass = "SeagrassBlock" => "horizon:class/seagrass",
    Shelf = "ShelfBlock" => "horizon:class/shelf",
    ShelfMushroom = "ShelfMushroomBlock" => "horizon:class/shelf_mushroom",
    ShulkerBox = "ShulkerBoxBlock" => "horizon:class/shulker_box",
    Slab = "SlabBlock" => "horizon:class/slab",
    SmallDripleaf = "SmallDripleafBlock" => "horizon:class/small_dripleaf",
    SnifferEgg = "SnifferEggBlock" => "horizon:class/sniffer_egg",
    SnowLayer = "SnowLayerBlock" => "horizon:class/snow_layer",
    SoulSand = "SoulSandBlock" => "horizon:class/soul_sand",
    Sponge = "SpongeBlock" => "horizon:class/sponge",
    WetSponge = "WetSpongeBlock" => "horizon:class/wet_sponge",
    SporeBlossom = "SporeBlossomBlock" => "horizon:class/spore_blossom",
    Stair = "StairBlock" => "horizon:class/stair",
    Stem = "StemBlock" => "horizon:class/stem",
    Stonecutter = "StonecutterBlock" => "horizon:class/stonecutter",
    SugarCane = "SugarCaneBlock" => "horizon:class/sugar_cane",
    SweetBerryBush = "SweetBerryBushBlock" => "horizon:class/sweet_berry_bush",
    TallFlower = "TallFlowerBlock" => "horizon:class/tall_flower",
    TallGrass = "TallGrassBlock" => "horizon:class/tall_grass",
    TallSeagrass = "TallSeagrassBlock" => "horizon:class/tall_seagrass",
    Target = "TargetBlock" => "horizon:class/target",
    Tnt = "TntBlock" => "horizon:class/tnt",
    TorchflowerCrop = "TorchflowerCropBlock" => "horizon:class/torchflower_crop",
    TrapDoor = "TrapDoorBlock" => "horizon:class/trap_door",
    TripWire = "TripWireBlock" => "horizon:class/trip_wire",
    TripWireHook = "TripWireHookBlock" => "horizon:class/trip_wire_hook",
    TurtleEgg = "TurtleEggBlock" => "horizon:class/turtle_egg",
    Vegetation = "VegetationBlock" => "horizon:class/vegetation",
    Vine = "VineBlock" => "horizon:class/vine",
    Wall = "WallBlock" => "horizon:class/wall",
    WaterloggedTransparent = "WaterloggedTransparentBlock" => "horizon:class/waterlogged_transparent",
    WeatheringCopperFull = "WeatheringCopperFullBlock" => "horizon:class/weathering_copper_full",
    Web = "WebBlock" => "horizon:class/web",
    CopperGolemStatue = "CopperGolemStatueBlock" => "horizon:class/copper_golem_statue",
    Beacon = "BeaconBlock" => "horizon:class/beacon",
    BrewingStand = "BrewingStandBlock" => "horizon:class/brewing_stand",
    Brushable = "BrushableBlock" => "horizon:class/brushable",
    Conduit = "ConduitBlock" => "horizon:class/conduit",
    EnchantingTable = "EnchantingTableBlock" => "horizon:class/enchanting_table",
    EndGateway = "EndGatewayBlock" => "horizon:class/end_gateway",
    EndPortal = "EndPortalBlock" => "horizon:class/end_portal",
    Spawner = "SpawnerBlock" => "horizon:class/spawner",
    TrialSpawner = "TrialSpawnerBlock" => "horizon:class/trial_spawner",
    Vault = "VaultBlock" => "horizon:class/vault",
    Barrier = "BarrierBlock" => "horizon:class/barrier",
    StructureVoid = "StructureVoidBlock" => "horizon:class/structure_void",
    Command = "CommandBlock" => "horizon:class/command",
    Structure = "StructureBlock" => "horizon:class/structure",
    Jigsaw = "JigsawBlock" => "horizon:class/jigsaw",
    TestBlock = "TestBlock" => "horizon:class/test_block",
    TestInstanceBlock = "TestInstanceBlock" => "horizon:class/test_instance_block",
    SmithingTable = "SmithingTableBlock" => "horizon:class/smithing_table",
    CartographyTable = "CartographyTableBlock" => "horizon:class/cartography_table",
    Netherrack = "NetherrackBlock" => "horizon:class/netherrack",
    Sculk = "SculkBlock" => "horizon:class/sculk",
    SculkCatalyst = "SculkCatalystBlock" => "horizon:class/sculk_catalyst",
    PotentSulfur = "PotentSulfurBlock" => "horizon:class/potent_sulfur",
    Honey = "HoneyBlock" => "horizon:class/honey",
    Slime = "SlimeBlock" => "horizon:class/slime",
    HeavyCore = "HeavyCoreBlock" => "horizon:class/heavy_core",
    CryingObsidian = "CryingObsidianBlock" => "horizon:class/crying_obsidian",
    // Appended, not inserted beside the other signs: class indices are
    // stored in the behaviour snapshot cache, so existing indices must not
    // move. `HangingSignBlock` is the shared parent of the ceiling/wall
    // hanging signs in every exported and name-known chain; without it
    // those chains silently lost their middle link.
    HangingSign = "HangingSignBlock" => "horizon:class/hanging_sign",
}

/// Java interfaces Horizon's port consults through `instanceof`.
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
        assert_eq!(Class::from_tag("horizon:class/nonexistent"), None);
        assert_eq!(Class::from_tag("#horizon:class/leaves"), None);
        assert_eq!(Class::from_java("leaves"), None);
    }

    #[test]
    fn chain_resolution_keeps_order_and_drops_unknowns_and_repeats() {
        // The name-known hanging-sign chain horizon-items synthesizes for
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
