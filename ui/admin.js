(function () {
    'use strict';

    // ============================================================================
    // 0. IPC ADAPTER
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
            console.warn('[ADMIN-IPC] Failed to bind Tauri invoke:', e);
        }
        return null;
    }

    async function invokeTauri(cmd, args) {
        args = args || {};
        var invokeFn = getTauriInvoke();
        if (!invokeFn) {
            console.error('[ADMIN-IPC-FATAL] No Tauri execution bridge found for command: ' + cmd);
            throw new Error('Tauri IPC context not found.');
        }
        return await invokeFn(cmd, args);
    }

    // ============================================================================
    // 1. DATA PARSING & RENDERING
    // ============================================================================
    var activeRecords = [];

    function escapeHtml(str) {
        return String(str)
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;')
            .replace(/'/g, '&#039;');
    }

    async function loadQuarantineQueue() {
        var container = document.getElementById('quarantine-container');
        var counter = document.getElementById('pending-count');

        try {
            console.log('[ADMIN] Fetching quarantine queue from SQLite...');
            var records = await invokeTauri('get_quarantine_records');
            activeRecords = Array.isArray(records) ? records : [];
            
            if (counter) counter.textContent = activeRecords.length;
            renderQueue(activeRecords);
        } catch (err) {
            console.error('[ADMIN-FETCH-FAIL]', err);
            if (container) {
                container.innerHTML = '<div class="empty-placeholder" style="color: var(--neon-red);">Failed to connect to backend: ' + escapeHtml(err) + '</div>';
            }
        }
    }

    function renderQueue(records) {
        var container = document.getElementById('quarantine-container');
        if (!container) return;
        container.innerHTML = '';

        if (!records || records.length === 0) {
            container.innerHTML = '<div class="empty-placeholder">Quarantine queue is empty. No pending repositories.</div>';
            return;
        }

        var categories = ["VPN / Proxy", "Bypass DPI", "OSINT", "Security Tools", "Utilities", "Other"];

        records.forEach(function (rec) {
            var card = document.createElement('div');
            card.className = 'quarantine-card';
            card.id = 'quarantine-card-' + rec.id;

            var categoryOptions = categories.map(function (c) {
                var selected = (rec.category === c) ? 'selected' : '';
                return '<option value="' + c + '" ' + selected + '>' + c + '</option>';
            }).join('');

            card.innerHTML = [
                '<div class="card-meta-line">',
                '    <a href="' + escapeHtml(rec.link) + '" target="_blank" class="repo-link">' + escapeHtml(rec.link.replace(/^https?:\/\//, '')) + ' ↗</a>',
                '    <span class="record-id-badge">RECORD ID #' + rec.id + '</span>',
                '</div>',
                '<div class="form-grid">',
                '    <div class="field-group">',
                '        <label>DESIGNATION / REPOSITORY NAME</label>',
                '        <input type="text" class="admin-input" id="q-name-' + rec.id + '" value="' + escapeHtml(rec.name || '') + '">',
                '    </div>',
                '    <div class="field-group">',
                '        <label>CLASSIFICATION</label>',
                '        <select class="admin-select" id="q-cat-' + rec.id + '">' + categoryOptions + '</select>',
                '    </div>',
                '</div>',
                '<div class="field-group">',
                '    <label>TAXONOMY TAGS (COMMA-SEPARATED)</label>',
                '    <input type="text" class="admin-input" id="q-tags-' + rec.id + '" value="' + escapeHtml(rec.tags || '') + '">',
                '</div>',
                '<div class="field-group">',
                '    <label>TECHNICAL SPECIFICATION (DESCRIPTION)</label>',
                '    <textarea class="admin-textarea" id="q-desc-' + rec.id + '" rows="3">' + escapeHtml(rec.description || '') + '</textarea>',
                '</div>',
                '<div class="actions-line">',
                '    <button class="btn-reject" id="btn-reject-' + rec.id + '">✖ REJECT &amp; DELETE</button>',
                '    <button class="btn-approve" id="btn-approve-' + rec.id + '">✔ APPROVE TO DATABASE</button>',
                '</div>'
            ].join('');

            // Approve Action Handler
            var approveBtn = card.querySelector('#btn-approve-' + rec.id);
            approveBtn.addEventListener('click', async function () {
                var payload = {
                    id: rec.id,
                    name: card.querySelector('#q-name-' + rec.id).value.trim(),
                    category: card.querySelector('#q-cat-' + rec.id).value,
                    tags: card.querySelector('#q-tags-' + rec.id).value.trim(),
                    description: card.querySelector('#q-desc-' + rec.id).value.trim()
                };

                try {
                    approveBtn.disabled = true;
                    await invokeTauri('approve_project', payload);
                    removeCard(rec.id);
                } catch (e) {
                    approveBtn.disabled = false;
                    alert('Approval error: ' + e);
                }
            });

            // Reject Action Handler
            var rejectBtn = card.querySelector('#btn-reject-' + rec.id);
            rejectBtn.addEventListener('click', async function () {
                try {
                    rejectBtn.disabled = true;
                    await invokeTauri('reject_project', { id: rec.id });
                    removeCard(rec.id);
                } catch (e) {
                    rejectBtn.disabled = false;
                    alert('Rejection error: ' + e);
                }
            });

            container.appendChild(card);
        });
    }

    function removeCard(id) {
        var card = document.getElementById('quarantine-card-' + id);
        if (card) {
            card.classList.add('resolving');
            setTimeout(function () {
                card.remove();
                activeRecords = activeRecords.filter(function (r) { return r.id !== id; });
                var counter = document.getElementById('pending-count');
                if (counter) counter.textContent = activeRecords.length;
                if (activeRecords.length === 0) {
                    renderQueue([]);
                }
            }, 250);
        }
    }

    // ============================================================================
    // 2. BOOTSTRAP HOOK
    // ============================================================================
    function initAdmin() {
        console.log('[ADMIN-BOOT] Initializing Quarantine Enclave...');
        var refreshBtn = document.getElementById('refreshBtn');
        if (refreshBtn) {
            refreshBtn.addEventListener('click', loadQuarantineQueue);
        }

        window.addEventListener('keydown', function (e) {
            if ((e.ctrlKey || e.metaKey) && e.shiftKey && (e.key === 'D' || e.key === 'd')) {
                e.preventDefault();
                alert("ADMIN TELEMETRY\nPending Records: " + activeRecords.length + "\nLast Error: " + (window.__LAST_SGK_ERROR__ || "None"));
            }
        });

        loadQuarantineQueue();
    }

    if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', initAdmin);
    } else {
        initAdmin();
    }
})();