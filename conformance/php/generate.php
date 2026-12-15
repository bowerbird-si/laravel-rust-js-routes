<?php

// Runs every case in ../cases through tightenco/ziggy v2.7.0 and writes ../fixtures/<group>.json
// plus ../fixtures/manifest.json with provenance.

declare(strict_types=1);

require __DIR__ . '/vendor/autoload.php';

use Illuminate\Config\Repository as ConfigRepository;
use Illuminate\Container\Container;
use Illuminate\Events\Dispatcher;
use Illuminate\Filesystem\Filesystem;
use Illuminate\Foundation\Application;
use Illuminate\Http\Request;
use Illuminate\Routing\Router;
use Illuminate\Routing\UrlGenerator;
use Illuminate\View\Compilers\BladeCompiler;
use Symfony\Component\Console\Input\ArrayInput;
use Symfony\Component\Console\Output\BufferedOutput;
use Tighten\Ziggy\BladeRouteGenerator;
use Tighten\Ziggy\CommandRouteGenerator;
use Tighten\Ziggy\Ziggy;

$casesDir = dirname(__DIR__) . '/cases';
$outDir = dirname(__DIR__) . '/fixtures';
@mkdir($outDir, 0o755, true);

$installed = json_decode((string) file_get_contents(__DIR__ . '/vendor/composer/installed.json'), true, flags: JSON_THROW_ON_ERROR);
$relevantPrefixes = ['tightenco/', 'laravel/', 'illuminate/', 'symfony/routing', 'symfony/http-foundation'];
$versions = [];
foreach ($installed['packages'] ?? $installed as $package) {
    $name = $package['name'];
    if ($name === 'tightenco/ziggy' || $name === 'laravel/framework' || str_starts_with($name, 'symfony/routing') || str_starts_with($name, 'symfony/http-foundation')) {
        $versions[$name] = $package['version'];
    }
}
ksort($versions);

$routeUmdPath = __DIR__ . '/vendor/tightenco/ziggy/dist/route.umd.js';
$routeUmdBytes = (string) file_get_contents($routeUmdPath);
$routeUmdSha256 = hash('sha256', $routeUmdBytes);

$caseFiles = glob($casesDir . '/*.json') ?: [];
sort($caseFiles);

$manifestFiles = [];
$totalCases = 0;

foreach ($caseFiles as $file) {
    $group = basename($file, '.json');
    $cases = json_decode((string) file_get_contents($file), true, flags: JSON_THROW_ON_ERROR);
    $out = [];
    foreach ($cases['cases'] as $case) {
        $out[] = [
            'id' => $case['id'],
            'out' => dispatch($case, $routeUmdBytes, $routeUmdSha256),
        ];
    }
    $fixtureFile = "{$group}.json";
    $fixture = [
        'generated_by' => [
            'generator' => 'conformance/php/generate.php',
            'php' => PHP_VERSION,
            'packages' => $versions,
        ],
        'group' => $group,
        'cases' => $out,
    ];
    file_put_contents(
        "{$outDir}/{$fixtureFile}",
        json_encode($fixture, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n"
    );
    $manifestFiles[$fixtureFile] = count($out);
    $totalCases += count($out);
}

$manifest = [
    'format_version' => 1,
    'generator' => 'conformance/php/generate.php',
    'php' => PHP_VERSION,
    'packages' => $versions,
    'route_umd_sha256' => $routeUmdSha256,
    'files' => $manifestFiles,
    'total_cases' => $totalCases,
];
file_put_contents(
    "{$outDir}/manifest.json",
    json_encode($manifest, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE) . "\n"
);

/**
 * Boot a fresh minimal Laravel application container for one conformance case.
 *
 * @param array<string, mixed> $case
 */
function bootApp(array $case, ?string $basePath = null): Application
{
    $basePath ??= sys_get_temp_dir();
    $app = new Application($basePath);
    Container::setInstance($app);

    $appUrl = (string) ($case['app_url'] ?? 'http://example.test');
    $config = new ConfigRepository([
        'app' => [
            'url' => $appUrl,
        ],
    ]);
    if (isset($case['config']) && is_array($case['config'])) {
        $config->set('ziggy', $case['config']);
    }
    $app->instance('config', $config);

    $events = new Dispatcher($app);
    $app->instance('events', $events);

    $router = new Router($events, $app);
    $app->instance('router', $router);

    registerRoutes($router, $case['routes'] ?? []);

    $request = Request::create($appUrl);
    $app->instance('request', $request);

    $url = new UrlGenerator($router->getRoutes(), $request);
    $url->forceRootUrl($appUrl);
    if (isset($case['defaults']) && is_array($case['defaults'])) {
        $url->defaults($case['defaults']);
    }
    $app->instance('url', $url);
    $app->instance('files', new Filesystem());

    Ziggy::clearRoutes();
    BladeRouteGenerator::$generated = false;

    return $app;
}

/**
 * @param array<int, array<string, mixed>> $routes
 */
function registerRoutes(Router $router, array $routes): void
{
    foreach ($routes as $def) {
        if (! empty($def['fallback'])) {
            $route = $router->fallback(static fn () => '');
        } else {
            $methods = $def['methods'] ?? ['GET'];
            $uri = (string) ($def['uri'] ?? '/');
            if ($methods === ['GET']) {
                $route = $router->get($uri, static fn () => '');
            } else {
                $route = $router->match($methods, $uri, static fn () => '');
            }
        }

        if (! empty($def['domain'])) {
            $route->domain((string) $def['domain']);
        }
        if (isset($def['name']) && $def['name'] !== null) {
            $route->name((string) $def['name']);
        }
        if (isset($def['wheres']) && is_array($def['wheres'])) {
            foreach ($def['wheres'] as $param => $expr) {
                $route->where((string) $param, (string) $expr);
            }
        }
        if (isset($def['middleware']) && is_array($def['middleware'])) {
            $route->middleware($def['middleware']);
        }
    }

    $router->getRoutes()->refreshNameLookups();
}

/**
 * @param array<string, mixed> $case
 */
function dispatch(array $case, string $routeUmdBytes, string $routeUmdSha256): mixed
{
    return match ($case['fn']) {
        'payload' => runPayload($case),
        'cache_clear' => runCacheClear($case),
        'blade' => runBlade($case, $routeUmdBytes, $routeUmdSha256),
        'blade_compile' => runBladeCompile($case),
        'command' => runCommand($case),
        default => throw new InvalidArgumentException("unknown fn {$case['fn']}"),
    };
}

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runPayload(array $case): array
{
    bootApp($case);

    $group = $case['group'] ?? null;
    $url = $case['url'] ?? null;
    $ziggy = new Ziggy($group, $url);

    if (isset($case['filter']) && is_array($case['filter'])) {
        $ziggy->filter(
            $case['filter']['patterns'] ?? [],
            (bool) ($case['filter']['include'] ?? true),
        );
    }

    return [
        'payload' => json_decode($ziggy->toJson(), false, flags: JSON_THROW_ON_ERROR),
        'json' => $ziggy->toJson(),
    ];
}

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runCacheClear(array $case): array
{
    $app = bootApp($case);
    /** @var Router $router */
    $router = $app->make('router');

    $before = array_keys((new Ziggy())->toArray()['routes']);
    registerRoutes($router, $case['added_routes'] ?? []);
    $cached = array_keys((new Ziggy())->toArray()['routes']);
    Ziggy::clearRoutes();
    $afterClear = array_keys((new Ziggy())->toArray()['routes']);

    return [
        'before_keys' => array_map('strval', $before),
        'cached_keys' => array_map('strval', $cached),
        'after_clear_keys' => array_map('strval', $afterClear),
    ];
}

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runBlade(array $case, string $routeUmdBytes, string $routeUmdSha256): array
{
    bootApp($case);

    $results = [];
    $skipHelper = (bool) (($case['config']['skip-route-function'] ?? false));

    foreach ($case['calls'] as $call) {
        $group = $call['group'] ?? null;
        $nonce = $call['nonce'] ?? null;
        $json = (bool) ($call['json'] ?? false);
        $wasGenerated = (bool) BladeRouteGenerator::$generated;

        $html = (new BladeRouteGenerator())->generate($group, $nonce, $json);

        if ($json) {
            $results[] = [
                'mode' => 'json',
                'html' => $html,
            ];
        } elseif ($wasGenerated) {
            $results[] = [
                'mode' => 'merge',
                'html' => $html,
            ];
        } elseif ($skipHelper) {
            $results[] = [
                'mode' => 'script_no_helper',
                'html' => $html,
            ];
        } else {
            $nonceAttr = $nonce ? " nonce=\"{$nonce}\"" : '';
            $openTag = "<script type=\"text/javascript\"{$nonceAttr}>";
            $prefix = "{$openTag}const Ziggy=";
            $suffix = ";{$routeUmdBytes}</script>";
            if (! str_starts_with($html, $prefix) || ! str_ends_with($html, $suffix)) {
                throw new RuntimeException("Unexpected full script output for case {$case['id']}");
            }
            $ziggyJson = substr($html, strlen($prefix), strlen($html) - strlen($prefix) - strlen($suffix));
            $results[] = [
                'mode' => 'script_with_helper',
                'open_tag' => $openTag,
                'ziggy_json' => $ziggyJson,
                'includes_route_function' => true,
                'route_function_sha256' => $routeUmdSha256,
                'close_tag' => '</script>',
            ];
        }
    }

    return ['calls' => $results];
}

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runBladeCompile(array $case): array
{
    $fs = new Filesystem();
    $cacheDir = sys_get_temp_dir() . '/ziggy-blade-' . bin2hex(random_bytes(8));
    $fs->ensureDirectoryExists($cacheDir);
    try {
        $compiler = new BladeCompiler($fs, $cacheDir);
        $compiler->directive(
            'routes',
            static fn ($group) => "<?php echo app('" . BladeRouteGenerator::class . "')->generate({$group}); ?>"
        );

        $compiled = [];
        foreach ($case['templates'] as $tpl) {
            $compiled[$tpl] = $compiler->compileString($tpl);
        }
        return ['compiled' => $compiled];
    } finally {
        $fs->deleteDirectory($cacheDir);
    }
}

/**
 * @param array<string, mixed> $case
 * @return array<string, mixed>
 */
function runCommand(array $case): array
{
    $fs = new Filesystem();
    $tmpDir = sys_get_temp_dir() . '/ziggy-cmd-' . bin2hex(random_bytes(8));
    $fs->ensureDirectoryExists($tmpDir);

    try {
        foreach ($case['precreate_dirs'] ?? [] as $dir) {
            $fs->ensureDirectoryExists("{$tmpDir}/{$dir}");
        }

        $app = bootApp($case, $tmpDir);

        $command = new CommandRouteGenerator();
        $command->setLaravel($app);

        $args = $case['args'] ?? [];
        $inputParams = [];
        if (isset($args['path'])) {
            $inputParams['path'] = $args['path'];
        }
        if (array_key_exists('types', $args)) {
            $inputParams['--types'] = $args['types'];
        }
        if (! empty($args['types_only'])) {
            $inputParams['--types-only'] = true;
        }
        if (! empty($args['realpath'])) {
            $inputParams['--realpath'] = true;
        }
        if (isset($args['url'])) {
            $inputParams['--url'] = $args['url'];
        }
        if (isset($args['group'])) {
            $inputParams['--group'] = $args['group'];
        }
        if (isset($args['except'])) {
            $inputParams['--except'] = $args['except'];
        }
        if (isset($args['only'])) {
            $inputParams['--only'] = $args['only'];
        }

        $input = new ArrayInput($inputParams);
        $output = new BufferedOutput();
        $exitCode = $command->run($input, $output);

        $files = [];
        $iterator = new RecursiveIteratorIterator(
            new RecursiveDirectoryIterator($tmpDir, FilesystemIterator::SKIP_DOTS)
        );
        foreach ($iterator as $fileInfo) {
            if ($fileInfo->isFile()) {
                $rel = ltrim(str_replace($tmpDir, '', $fileInfo->getPathname()), '/');
                $files[$rel] = (string) file_get_contents($fileInfo->getPathname());
            }
        }
        ksort($files);

        return [
            'exit_code' => $exitCode,
            'stdout' => trim($output->fetch()),
            'files' => $files,
        ];
    } finally {
        $fs->deleteDirectory($tmpDir);
    }
}
