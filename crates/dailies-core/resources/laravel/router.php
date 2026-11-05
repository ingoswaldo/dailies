<?php

// Dailies' router for PHP's built-in server (EN-15, ADR-0010). The laravel preset runs it
// from the app's top folder as `php -S 127.0.0.1:<port> -t public <this file>`.
//
// A session URL is HTTPS, but Dailies' proxy reaches the app over plain HTTP, and Laravel
// trusts no proxy's `X-Forwarded-Proto` unless the app says so. So this tells Laravel the
// request came over HTTPS, then hands it to Laravel's own router the way `php artisan serve`
// does, from `public/`. It returns what that router returns: `false` has PHP serve a static
// file itself.

$_SERVER['HTTPS'] = 'on';

$public = $_SERVER['DOCUMENT_ROOT'];
chdir($public);

return require dirname($public).'/vendor/laravel/framework/src/Illuminate/Foundation/resources/server.php';
