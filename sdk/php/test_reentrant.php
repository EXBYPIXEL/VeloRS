<?php
declare(strict_types=1);
require __DIR__ . '/Velors.php';
use Velors\{PluginBase, On, Command};
final class ReentrantTest extends PluginBase {
    #[On('world.spawn_change', phase: 'after')]
    public function after($event): void {
        $this->hostCall('log', ['message' => 'callback']);
    }
    #[Command('reentrant')]
    public function test($sender, array $args): string {
        $result = $this->getWorld()->setSpawn(1,64,2);
        return ($result['queued'] ?? false) ? 'outer-ok' : 'outer-failed';
    }
}
(new ReentrantTest())->run();
