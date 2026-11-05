(function () {
    'use strict';

    // ============================================================================
    // 0. TELEMETRY TRAP & SAFE STORAGE
    // ============================================================================
    window.__SGK_ERRORS__ = window.__SGK_ERRORS__ || [];
    window.__LAST_SGK_ERROR__ = null;

    window.addEventListener('error', function (event) {
        var err = event.message + ' at ' + event.filename + ':' + event.lineno + ':' + event.colno + '\n' + (event.error && event.error.stack ? event.error.stack : '');
        window.__LAST_SGK_ERROR__ = err;
        window.__SGK_ERRORS__.push(err);
        console.error('[SGK-TRAP]', err);
    });

    window.addEventListener('unhandledrejection', function (event) {
        var reason = (event.reason && event.reason.stack) ? event.reason.stack : event.reason;
        window.__LAST_SGK_ERROR__ = String(reason);
        window.__SGK_ERRORS__.push(String(reason));
        console.error('[SGK-PROMISE-TRAP]', reason);
    });

    var safeStorage = {
        get: function (key, fallback) {
            try {
                var data = localStorage.getItem(key);
                return data ? JSON.parse(data) : fallback;
            } catch (e) {
                console.warn('[STORAGE] Read error for key "' + key + '":', e);
                return fallback;
            }
        },
        set: function (key, val) {
            try {
                localStorage.setItem(key, JSON.stringify(val));
            } catch (e) {
                console.warn('[STORAGE] Write error for key "' + key + '":', e);
            }
        },
        remove: function (key) {
            try {
                localStorage.removeItem(key);
            } catch (e) {
                console.warn('[STORAGE] Remove error for key "' + key + '":', e);
            }
        }
    };

    // ============================================================================
    // 1. STRICT TAURI IPC ADAPTER (ZERO MOCKS)
    // ============================================================================
    function getTauriInvoke() {
        try {
            if (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function') {
                return window.__TAURI__.core.invoke;
            }
            if (window.__TAURI__ && typeof window.__TAURI__.invoke === 'function') {
                return window.__TAURI__.invoke;
            }
        } catch (e) {
            console.warn('[IPC] Failed to resolve Tauri invoke handle:', e);
        }
        return null;
    }

    var isTauri = Boolean(getTauriInvoke());

    async function invokeTauri(cmd, args) {
        args = args || {};
        var invokeFn = getTauriInvoke();
        if (!invokeFn) {
            console.error('[IPC-FATAL] No Tauri execution bridge found for command: ' + cmd);
            throw new Error('Tauri IPC context not found.');
        }
        try {
            console.log('[IPC ->] ' + cmd, args);
            var res = await invokeFn(cmd, args);
            console.log('[IPC <-] ' + cmd, res);
            return res;
        } catch (err) {
            console.error('[IPC-ERROR] Command "' + cmd + '" execution failed:', err);
            throw err;
        }
    }

    // ============================================================================
    // 2. INTERNATIONALIZATION (I18N)
    // ============================================================================
    var translations = {
        en: {
            tabRadar: "RADAR (SEARCH)",
            tabMatrix: "DATABASE (ALL)",
            tabBookmarks: "FAVORITES",
            engineOnline: "LOCAL DB READY",
            radarSubtitle: "Neural Vector Navigation for High-Value Codebases",
            searchBtn: "SEARCH",
            filterLead: "PRESETS:",
            resultsLabel: "DISCOVERED REPOSITORIES:",
            newSearch: "← NEW SEARCH",
            matrixTitle: "DATABASE INDEX",
            matrixSub: "Local catalog of all verified, high-performance repositories.",
            bookmarksTitle: "FAVORITES",
            bookmarksSub: "Pinned repositories preserved on local disk.",
            clearBookmarks: "CLEAR ALL",
            modalStars: "STARS",
            modalForks: "FORKS",
            modalIssues: "ISSUES",
            chartHeading: "RELEASE DOWNLOAD TELEMETRY",
            inspectBtn: "INSPECT",
            emptyDatabase: "Database is empty.",
            emptyBookmarks: "No favorites saved. Pin repositories with the ★ button.",
            emptyRadar: "No matching repositories found in database."
        },
        ru: {
            tabRadar: "РАДАР (ПОИСК)",
            tabMatrix: "БАЗА (ВСЕ)",
            tabBookmarks: "ИЗБРАННОЕ",
            engineOnline: "БАЗА ГОТОВА",
            radarSubtitle: "Векторный поиск по проверенным открытым репозиториям",
            searchBtn: "ПОИСК",
            filterLead: "ПРЕСЕТЫ:",
            resultsLabel: "НАЙДЕННЫЕ РЕПОЗИТОРИИ:",
            newSearch: "← НОВЫЙ ПОИСК",
            matrixTitle: "КАТАЛОГ БАЗЫ ДАННЫХ",
            matrixSub: "Локальный реестр проверенных высокопроизводительных репозиториев.",
            bookmarksTitle: "ИЗБРАННОЕ",
            bookmarksSub: "Закладки, сохраненные на локальном диске.",
            clearBookmarks: "ОЧИСТИТЬ ВСЕ",
            modalStars: "ЗВЕЗДЫ",
            modalForks: "ФОРКИ",
            modalIssues: "ОШИБКИ",
            chartHeading: "СТАТИСТИКА СКАЧИВАНИЙ РЕЛИЗОВ",
            inspectBtn: "ОБЗОР",
            emptyDatabase: "База данных пуста.",
            emptyBookmarks: "Нет закладок. Добавляйте проекты с помощью кнопки ★.",
            emptyRadar: "В базе данных не найдено совпадений."
        }
    };

    var currentAppLang = 'en';

    function applyLanguage(lang) {
        try {
            currentAppLang = lang;
            var t = translations[lang];

            document.querySelectorAll('[data-i18n]').forEach(function (el) {
                var key = el.getAttribute('data-i18n');
                if (t[key]) el.textContent = t[key];
            });

            var langBtn = document.getElementById('langToggleBtn');
            if (langBtn) langBtn.textContent = lang.toUpperCase();

            if (activeRadarResults.length > 0) renderCards(activeRadarResults, 'radar-cards-grid', t.emptyRadar);
            if (activeMatrixProjects.length > 0) renderCards(activeMatrixProjects, 'matrix-cards-grid', t.emptyDatabase);
            renderBookmarksView();
            console.log('[I18N] Language switched to: ' + lang);
        } catch (e) {
            console.error('[I18N-ERROR] applyLanguage failed:', e);
        }
    }

    // ============================================================================
    // 3. BOOKMARK REPOSITORY
    // ============================================================================
    function getBookmarks() {
        return safeStorage.get('sgk_favorites_v5', []);
    }

    function toggleBookmark(project) {
        var bookmarks = getBookmarks();
        var idx = bookmarks.findIndex(function (b) { return b.link === project.link; });
        var isNowSaved = false;

        if (idx >= 0) {
            bookmarks.splice(idx, 1);
        } else {
            bookmarks.push(project);
            isNowSaved = true;
        }

        safeStorage.set('sgk_favorites_v5', bookmarks);
        updateBookmarkBadge();
        return isNowSaved;
    }

    function updateBookmarkBadge() {
        try {
            var badge = document.getElementById('bookmark-count-badge');
            if (badge) badge.textContent = getBookmarks().length;
        } catch (e) {
            console.error('[BADGE-ERROR] updateBookmarkBadge failed:', e);
        }
    }

    // ============================================================================
    // 4. WORKSPACE CONTROLLER
    // ============================================================================
    var activeRadarResults = [];
    var activeMatrixProjects = [];
    var releaseChartInstance = null;

    function initDebugKeystroke() {
        window.addEventListener('keydown', function (e) {
            if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === 'D' || e.key === 'd')) {
                e.preventDefault();
                var diagnostics = [
                    "=== SEARCHGITKILLER DIAGNOSTIC LOG ===",
                    "Timestamp: " + new Date().toISOString(),
                    "Tauri Native Context: " + isTauri,
                    "Document ReadyState: " + document.readyState,
                    "Locale: " + currentAppLang,
                    "Bookmarks Count: " + getBookmarks().length,
                    "Radar Results in Memory: " + activeRadarResults.length,
                    "Matrix Cache in Memory: " + activeMatrixProjects.length,
                    "\n--- LAST ERROR ---",
                    window.__LAST_SGK_ERROR__ || "None. Environment operational."
                ].join('\n');
                alert(diagnostics);
            }
        });
    }

    function initTabNavigation() {
        var tabs = document.querySelectorAll('.nav-tab');
        var contents = document.querySelectorAll('.tab-content');

        if (!tabs.length || !contents.length) {
            console.warn('[NAV] Tab nodes missing.');
            return;
        }

        tabs.forEach(function (tab) {
            tab.addEventListener('click', function (e) {
                e.preventDefault();
                var targetTab = tab.getAttribute('data-tab');
                console.log('[NAV] Switching to tab: ' + targetTab);

                tabs.forEach(function (t) { t.classList.remove('active'); });
                contents.forEach(function (c) { c.classList.remove('active'); });

                tab.classList.add('active');
                var targetContent = document.getElementById('tab-' + targetTab);
                if (targetContent) {
                    targetContent.classList.add('active');
                }

                if (targetTab === 'matrix') loadMatrixCatalog();
                if (targetTab === 'bookmarks') renderBookmarksView();
            });
        });
    }

    function initLanguageToggle() {
        var btn = document.getElementById('langToggleBtn');
        if (!btn) return;
        btn.addEventListener('click', function (e) {
            e.preventDefault();
            applyLanguage(currentAppLang === 'en' ? 'ru' : 'en');
        });
    }

    function initRadarSearch() {
        var input = document.getElementById('searchInput');
        var searchBtn = document.getElementById('searchBtn');
        var heroBlock = document.getElementById('search-hero');
        var resultsView = document.getElementById('radar-results-view');
        var resetBtn = document.getElementById('radar-reset-btn');

        if (!input || !searchBtn) return;

        async function executeSearch(queryOverride) {
            var query = queryOverride || input.value.trim();
            if (!query) return;

            console.log('[SEARCH] Dispatching query: "' + query + '"');

            if (query.toLowerCase() === 'killerzero') {
                triggerGeassEasterEgg();
                input.value = '';
                return;
            }

            try {
                var results = await invokeTauri('search', { query: query });
                activeRadarResults = Array.isArray(results) ? results : [];

                if (heroBlock) heroBlock.style.display = 'none';
                if (resultsView) resultsView.style.display = 'block';

                var countEl = document.getElementById('radar-results-count');
                if (countEl) countEl.textContent = activeRadarResults.length;

                renderCards(activeRadarResults, 'radar-cards-grid', translations[currentAppLang].emptyRadar);
            } catch (e) {
                console.error('[SEARCH-FAIL] Query error:', e);
                renderCards([], 'radar-cards-grid', translations[currentAppLang].emptyRadar);
            }
        }

        searchBtn.addEventListener('click', function () { executeSearch(); });
        input.addEventListener('keydown', function (e) {
            if (e.key === 'Enter') {
                e.preventDefault();
                executeSearch();
            }
        });

        document.querySelectorAll('.filter-chip').forEach(function (chip) {
            chip.addEventListener('click', function () {
                var q = chip.getAttribute('data-query');
                if (q) {
                    input.value = q;
                    executeSearch(q);
                }
            });
        });

        if (resetBtn) {
            resetBtn.addEventListener('click', function () {
                if (resultsView) resultsView.style.display = 'none';
                if (heroBlock) heroBlock.style.display = 'flex';
                input.value = '';
                input.focus();
            });
        }
    }

    function escapeHtml(str) {
        return String(str)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;')
            .replace(/'/g, '&#039;');
    }

    function renderCards(projects, containerId, emptyMessage) {
        var container = document.getElementById(containerId);
        if (!container) return;
        container.innerHTML = '';

        if (!projects || projects.length === 0) {
            var msg = emptyMessage || translations[currentAppLang].emptyDatabase;
            container.innerHTML = '<div style="grid-column: 1/-1; text-align: center; padding: 60px 0; color: var(--text-dim); font-size: 14px;">' + escapeHtml(msg) + '</div>';
            return;
        }

        var bookmarks = getBookmarks();

        projects.forEach(function (project) {
            var isBookmarked = bookmarks.some(function (b) { return b.link === project.link; });
            var card = document.createElement('div');
            card.className = 'repo-card';

            var desc = (currentAppLang === 'ru' && project.description) ? project.description : (project.desc_en || project.description || '');
            var score = project.score ? (project.score * 100).toFixed(0) + '% MATCH' : 'VERIFIED';

            card.innerHTML = [
                '<div class="card-topbar">',
                '    <h3 class="card-repo-title">' + escapeHtml(project.name || 'Unnamed') + '</h3>',
                '    <span class="card-score-badge">' + score + '</span>',
                '</div>',
                '<p class="card-body-desc">' + escapeHtml(desc) + '</p>',
                '<div class="card-footer-strip">',
                '    <span class="card-category-tag">' + escapeHtml(project.category || 'General') + '</span>',
                '    <div class="card-action-cluster">',
                '        <button class="card-bookmark-btn ' + (isBookmarked ? 'active' : '') + '" title="Bookmark">★</button>',
                '        <button class="card-inspect-btn">' + translations[currentAppLang].inspectBtn + '</button>',
                '    </div>',
                '</div>'
            ].join('');

            card.addEventListener('click', function () { openInspectionModal(project); });

            var bookmarkBtn = card.querySelector('.card-bookmark-btn');
            if (bookmarkBtn) {
                bookmarkBtn.addEventListener('click', function (e) {
                    e.stopPropagation();
                    var isSaved = toggleBookmark(project);
                    bookmarkBtn.classList.toggle('active', isSaved);
                });
            }

            container.appendChild(card);
        });
    }

    async function loadMatrixCatalog() {
        try {
            console.log('[MATRIX] Fetching verified database records...');
            var allProjects = await invokeTauri('search', { query: '' });
            activeMatrixProjects = Array.isArray(allProjects) ? allProjects : [];
            renderCards(activeMatrixProjects, 'matrix-cards-grid', translations[currentAppLang].emptyDatabase);
        } catch (e) {
            console.error('[MATRIX-FAIL] Query error:', e);
            renderCards([], 'matrix-cards-grid', translations[currentAppLang].emptyDatabase);
        }
    }

    function initMatrixCatalog() {
        var filterInput = document.getElementById('matrixFilterInput');
        if (!filterInput) return;
        filterInput.addEventListener('input', function () {
            var q = filterInput.value.toLowerCase().trim();
            var filtered = activeMatrixProjects.filter(function (p) {
                return (p.name && p.name.toLowerCase().includes(q)) ||
                       (p.description && p.description.toLowerCase().includes(q)) ||
                       (p.category && p.category.toLowerCase().includes(q));
            });
            renderCards(filtered, 'matrix-cards-grid', translations[currentAppLang].emptyDatabase);
        });
    }

    function renderBookmarksView() {
        var bookmarks = getBookmarks();
        var grid = document.getElementById('bookmarks-cards-grid');
        if (!grid) return;
        grid.innerHTML = '';

        if (!bookmarks || bookmarks.length === 0) {
            grid.innerHTML = '<div style="grid-column: 1/-1; text-align: center; padding: 60px 0; color: var(--text-dim); font-size: 14px;">' + translations[currentAppLang].emptyBookmarks + '</div>';
            return;
        }

        renderCards(bookmarks, 'bookmarks-cards-grid', translations[currentAppLang].emptyBookmarks);

        var clearBtn = document.getElementById('clearBookmarksBtn');
        if (clearBtn) {
            clearBtn.onclick = function () {
                safeStorage.remove('sgk_favorites_v5');
                renderBookmarksView();
                updateBookmarkBadge();
            };
        }
    }

    async function openInspectionModal(project) {
        var modal = document.getElementById('projectModal');
        if (!modal) return;

        document.getElementById('modal-title').textContent = project.name || 'Unnamed';
        document.getElementById('modal-category').textContent = project.category || 'General';
        document.getElementById('modal-match').textContent = project.score ? (project.score * 100).toFixed(0) + '% MATCH' : 'VERIFIED';

        var desc = (currentAppLang === 'ru' && project.description) ? project.description : (project.desc_en || project.description || '');
        document.getElementById('modal-desc').textContent = desc;

        var linkEl = document.getElementById('modal-link');
        var linkText = document.getElementById('modal-link-text');
        if (linkEl && linkText && project.link) {
            linkEl.href = project.link;
            linkText.textContent = project.link.replace(/^https?:\/\//, '');
        }

        modal.classList.add('active');

        var link = project.link || '';
        var match = link.match(/github\.com\/([^\/]+)\/([^\/]+)/);
        if (!match) return;

        var owner = match[1];
        var repo = match[2].replace('.git', '');

        try {
            var rawInfo = await invokeTauri('fetch_github_api', { path: 'repos/' + owner + '/' + repo });
            var repoInfo = JSON.parse(rawInfo);

            var starsEl = document.getElementById('modal-stars');
            var forksEl = document.getElementById('modal-forks');
            var issuesEl = document.getElementById('modal-issues');

            if (starsEl) starsEl.textContent = repoInfo.stargazers_count ? repoInfo.stargazers_count.toLocaleString() : '--';
            if (forksEl) forksEl.textContent = repoInfo.forks_count ? repoInfo.forks_count.toLocaleString() : '--';
            if (issuesEl) issuesEl.textContent = repoInfo.open_issues_count ? repoInfo.open_issues_count.toLocaleString() : '--';

            var rawReleases = await invokeTauri('fetch_github_api', { path: 'repos/' + owner + '/' + repo + '/releases?per_page=6' });
            var releases = JSON.parse(rawReleases);
            renderReleaseChart(releases);
        } catch (e) {
            console.warn('[TELEMETRY] Telemetry fetch skipped:', e);
        }
    }

    function renderReleaseChart(releases) {
        if (typeof Chart === 'undefined') return;

        var canvas = document.getElementById('modalReleaseChart');
        if (!canvas) return;
        var ctx = canvas.getContext('2d');
        if (!ctx) return;

        if (releaseChartInstance) {
            releaseChartInstance.destroy();
            releaseChartInstance = null;
        }

        var labels = [];
        var downloads = [];

        if (Array.isArray(releases) && releases.length > 0) {
            releases.reverse().forEach(function (r) {
                labels.push(r.tag_name || 'REL');
                var total = r.assets ? r.assets.reduce(function (acc, a) { return acc + (a.download_count || 0); }, 0) : 0;
                downloads.push(total);
            });
        } else {
            labels.push('LATEST');
            downloads.push(0);
        }

        try {
            releaseChartInstance = new Chart(ctx, {
                type: 'bar',
                data: {
                    labels: labels,
                    datasets: [{
                        data: downloads,
                        backgroundColor: 'rgba(0, 208, 255, 0.45)',
                        borderColor: '#00d0ff',
                        borderWidth: 1.5,
                        borderRadius: 4
                    }]
                },
                options: {
                    responsive: true,
                    maintainAspectRatio: false,
                    plugins: { legend: { display: false } },
                    scales: {
                        x: { grid: { display: false }, ticks: { color: '#8ca3be', font: { family: 'Consolas, monospace' } } },
                        y: { grid: { color: 'rgba(0, 208, 255, 0.08)' }, ticks: { color: '#8ca3be', font: { family: 'Consolas, monospace' } } }
                    }
                }
            });
        } catch (err) {
            console.error('[CHART-ERROR] Chart render failed:', err);
        }
    }

    function initModalEvents() {
        var modal = document.getElementById('projectModal');
        var closeBtn = document.getElementById('closeModalBtn');
        if (!modal) return;

        if (closeBtn) {
            closeBtn.addEventListener('click', function () { modal.classList.remove('active'); });
        }

        modal.addEventListener('click', function (e) {
            if (e.target === modal) modal.classList.remove('active');
        });

        window.addEventListener('keydown', function (e) {
            if (e.key === 'Escape' && modal.classList.contains('active')) {
                modal.classList.remove('active');
            }
        });
    }

    // ============================================================================
    // 5. AMBIENT BACKGROUND & EASTER EGG
    // ============================================================================
    function initAmbientMesh() {
        var canvas = document.getElementById('ambient-canvas');
        if (!canvas) return;
        var ctx = canvas.getContext('2d');
        if (!ctx) return;

        var width = 0, height = 0, nodes = [];

        function resize() {
            width = canvas.width = window.innerWidth;
            height = canvas.height = window.innerHeight;
        }
        window.addEventListener('resize', resize);
        resize();

        for (var i = 0; i < 55; i++) {
            nodes.push({
                x: Math.random() * width,
                y: Math.random() * height,
                vx: (Math.random() - 0.5) * 0.35,
                vy: (Math.random() - 0.5) * 0.35,
                size: Math.random() * 2 + 1.2
            });
        }

        function render() {
            ctx.clearRect(0, 0, width, height);

            for (var i = 0; i < nodes.length; i++) {
                var n = nodes[i];
                n.x += n.vx;
                n.y += n.vy;

                if (n.x < 0 || n.x > width) n.vx *= -1;
                if (n.y < 0 || n.y > height) n.vy *= -1;

                ctx.fillStyle = '#00d0ff';
                ctx.shadowBlur = 6;
                ctx.shadowColor = '#00d0ff';
                ctx.beginPath();
                ctx.arc(n.x, n.y, n.size, 0, Math.PI * 2);
                ctx.fill();

                for (var j = i + 1; j < nodes.length; j++) {
                    var n2 = nodes[j];
                    var d = Math.hypot(n.x - n2.x, n.y - n2.y);
                    if (d < 140) {
                        ctx.shadowBlur = 0;
                        ctx.strokeStyle = 'rgba(0, 208, 255, ' + (0.35 * (1 - d / 140)) + ')';
                        ctx.lineWidth = 1;
                        ctx.beginPath();
                        ctx.moveTo(n.x, n.y);
                        ctx.lineTo(n2.x, n2.y);
                        ctx.stroke();
                    }
                }
            }
            requestAnimationFrame(render);
        }
        render();
    }

    function triggerGeassEasterEgg() {
        var portal = document.getElementById('geass-easter-egg');
        if (!portal) return;
        portal.style.position = 'fixed';
        portal.style.top = '0';
        portal.style.left = '0';
        portal.style.width = '100vw';
        portal.style.height = '100vh';
        portal.style.zIndex = '99999';
        portal.style.background = 'radial-gradient(circle, rgba(255, 30, 80, 0.45) 0%, #030712 90%)';
        portal.style.display = 'flex';
        portal.style.alignItems = 'center';
        portal.style.justifyContent = 'center';
        portal.innerHTML = '<h1 style="color: #ff3366; font-size: 3rem; text-shadow: 0 0 30px #ff3366; font-family: Consolas, monospace; letter-spacing: 2px;">OBEY THE ABSOLUTE PROTOCOL.</h1>';

        setTimeout(function () {
            portal.style.display = 'none';
            portal.innerHTML = '';
        }, 3500);
    }

    // ============================================================================
    // 6. INITIALIZATION BOOTSTRAP
    // ============================================================================
    function bootstrapApp() {
        console.log('[BOOTSTRAP] Launching consumer search interface...');

        var subsystems = [
            { name: 'Diagnostic Keystroke', fn: initDebugKeystroke },
            { name: 'Ambient Mesh', fn: initAmbientMesh },
            { name: 'Tab Navigation', fn: initTabNavigation },
            { name: 'Radar Search', fn: initRadarSearch },
            { name: 'Matrix Catalog', fn: initMatrixCatalog },
            { name: 'Modal Events', fn: initModalEvents },
            { name: 'Language Toggle', fn: initLanguageToggle },
            { name: 'Bookmark Badge', fn: updateBookmarkBadge }
        ];

        subsystems.forEach(function (sub) {
            try {
                console.log('[BOOTSTRAP] Binding ' + sub.name + '...');
                sub.fn();
            } catch (err) {
                console.error('[BOOTSTRAP-FAIL] ' + sub.name + ' error:', err);
            }
        });

        console.log('[BOOTSTRAP] Application ready.');
    }

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', bootstrapApp);
    } else {
        bootstrapApp();
    }
})();