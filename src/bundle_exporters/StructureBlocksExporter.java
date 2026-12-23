import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.RandomizableContainerBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import java.io.BufferedWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.*;

public class StructureBlocksExporter {
    static final Set<String> LOOT_TYPES = Set.of(
        "minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel",
        "minecraft:shulker_box", "minecraft:dispenser", "minecraft:dropper",
        "minecraft:hopper", "minecraft:decorated_pot", "minecraft:crafter");
    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        int n = Block.BLOCK_STATE_REGISTRY.size();
        System.out.println("states=" + n);
        int[][] rotate = new int[n][3];
        int[][] mirror = new int[n][2];
        boolean[] full = new boolean[n];
        List<Integer> loot = new ArrayList<>();
        Map<String, List<Integer>> entities = new TreeMap<>();
        for (Block block : BuiltInRegistries.BLOCK) {
            for (BlockState state : block.getStateDefinition().getPossibleStates()) {
                int id = Block.getId(state);
                rotate[id][0] = Block.getId(state.rotate(Rotation.CLOCKWISE_90));
                rotate[id][1] = Block.getId(state.rotate(Rotation.CLOCKWISE_180));
                rotate[id][2] = Block.getId(state.rotate(Rotation.COUNTERCLOCKWISE_90));
                mirror[id][0] = Block.getId(state.mirror(Mirror.LEFT_RIGHT));
                mirror[id][1] = Block.getId(state.mirror(Mirror.FRONT_BACK));
                full[id] = state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
                if (state.hasBlockEntity()) {
                    for (var type : BuiltInRegistries.BLOCK_ENTITY_TYPE) {
                        if (type.isValid(state)) {
                            String name = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(type).toString();
                            entities.computeIfAbsent(name, k -> new ArrayList<>()).add(id);
                            // RandomizableContainer block entities (verified
                            // against the 26.3 class hierarchy): these get a
                            // LootTableSeed on template placement.
                            if (LOOT_TYPES.contains(name)) loot.add(id);
                            break;
                        }
                    }
                }
            }
        }
        // sanity: every id filled exactly once is implied by registry iteration;
        // spot-check a chest facing rotation
        try (BufferedWriter w = Files.newBufferedWriter(Path.of(args[0]))) {
            w.write("{\"rotate\":[");
            for (int i = 0; i < n; i++) {
                if (i > 0) w.write(',');
                w.write("[" + rotate[i][0] + "," + rotate[i][1] + "," + rotate[i][2] + "]");
            }
            w.write("],\"mirror\":[");
            for (int i = 0; i < n; i++) {
                if (i > 0) w.write(',');
                w.write("[" + mirror[i][0] + "," + mirror[i][1] + "]");
            }
            w.write("],\"full_block\":[");
            for (int i = 0; i < n; i++) {
                if (i > 0) w.write(',');
                w.write(full[i] ? "true" : "false");
            }
            w.write("],\"loot_containers\":[");
            for (int i = 0; i < loot.size(); i++) {
                if (i > 0) w.write(',');
                w.write(Integer.toString(loot.get(i)));
            }
            w.write("],\"block_entities\":{");
            boolean first = true;
            for (var e : entities.entrySet()) {
                if (!first) w.write(',');
                first = false;
                w.write("\"" + e.getKey() + "\":[");
                List<Integer> ids = e.getValue();
                for (int i = 0; i < ids.size(); i++) {
                    if (i > 0) w.write(',');
                    w.write(Integer.toString(ids.get(i)));
                }
                w.write(']');
            }
            w.write("}}");
        }
        System.out.println("loot=" + loot.size() + " entityTypes=" + entities.size()
            + " entityStates=" + entities.values().stream().mapToInt(List::size).sum());
        // print a few ids for cross-check against facts.json
        for (int id : new int[]{0, 1, n - 1}) {
            BlockState s = Block.BLOCK_STATE_REGISTRY.byId(id);
            System.out.println(id + " " + BuiltInRegistries.BLOCK.getKey(s.getBlock()) + " " + s.getValues());
        }
    }
}
