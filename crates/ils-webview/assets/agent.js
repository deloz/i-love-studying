(function () {
  'use strict';
  if (window.top !== window.self) return;
  if (window.__ILS_AGENT__) return;

  var cfg = { autoPlay: false, oneShotPlay: false, muted: true, openUserId: '' };
  var manualPaused = false;
  var lastHref = location.href;
  var lastTitle = '';
  var lastTrustedPointer = null;
  var lastIdleClickAt = 0;
  var lastKeepAliveAt = 0;
  var KEEP_ALIVE_INTERVAL_MS = 60000;
  var IDLE_CLICK_COOLDOWN_MS = 1200;
  var conflictReported = '';
  var endedReportedKey = '';
  var oneShotPlayedKey = '';
  var accessDeniedReportedHref = '';
  var loginErrorReportedHref = '';
  var qrClickReportedHref = '';
  var lastPlayAttemptAt = 0;
  var lastBigBtnClickAt = 0;
  var lastBlockedReportAt = 0;
  var resumedReportedKey = '';
  var qrClickedAt = 0;
  var recordTimes = [];
  var lastStatusSignature = '';
  var lastStatusSentAt = 0;
  var lastTimeupdateSentAt = 0;
  var tickTimer = null;
  var boundVideo = null;

  function post(payload) {
    try {
      payload.source = 'ils';
      window.ipc.postMessage(JSON.stringify(payload));
    } catch (err) {
      /* IPC is unavailable on pages outside the app session. */
    }
  }

  function normText(raw) {
    return String(raw == null ? '' : raw)
      .replace(/\s+/g, ' ')
      .trim();
  }

  function normLabel(raw) {
    return String(raw == null ? '' : raw)
      .replace(/\s+/g, '')
      .trim();
  }

  function isVisible(el) {
    if (!el || !el.getBoundingClientRect) return false;
    var rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    try {
      var style = window.getComputedStyle(el);
      if (!style) return true;
      if (
        style.display === 'none' ||
        style.visibility === 'hidden' ||
        style.visibility === 'collapse'
      ) {
        return false;
      }
      if (parseFloat(style.opacity || '1') === 0) return false;
    } catch (err) {
      /* Ignore detached nodes. */
    }
    return true;
  }

  function parseRoute(href) {
    try {
      var u = new URL(href);
      if (u.origin !== 'https://qy.51vj.cn') return null;
      var m = /^\/app\/weschool\/courseware\/(\d+)\/(\d+)\/?$/.exec(u.pathname);
      if (!m) return null;
      var chapterId = Number(m[1]);
      var coursewareId = Number(m[2]);
      var courseId = Number(u.searchParams.get('courseId'));
      var planId = Number(u.searchParams.get('planId'));
      if (!Number.isInteger(chapterId) || chapterId < 0) return null;
      if (!Number.isInteger(coursewareId) || coursewareId <= 0) return null;
      if (!Number.isInteger(courseId) || courseId <= 0) return null;
      if (!Number.isInteger(planId) || planId <= 0) return null;
      return {
        courseId: courseId,
        studyPlanId: planId,
        chapterId: chapterId,
        coursewareId: coursewareId,
        routeKey: courseId + ':' + planId + ':' + chapterId + ':' + coursewareId,
      };
    } catch (err) {
      return null;
    }
  }

  function parsePercent(raw) {
    var text = String(raw == null ? '' : raw).replace(/\s+/g, '');
    var m = /^(\d{1,3})%$/.exec(text);
    if (!m) return null;
    var value = Number(m[1]);
    if (!Number.isInteger(value) || value < 0 || value > 100) return null;
    return value;
  }

  function readPercent() {
    var svgs = document.querySelectorAll('svg[viewBox="0 0 36 36"]');
    for (var i = 0; i < svgs.length; i += 1) {
      var svg = svgs[i];
      if (!svg.querySelector('circle[stroke-dasharray="101"]')) continue;
      var container =
        (svg.parentElement && svg.parentElement.parentElement) ||
        svg.parentElement;
      if (!container || !isVisible(container)) continue;
      var labels = container.querySelectorAll('div, span');
      for (var j = 0; j < labels.length; j += 1) {
        var label = labels[j];
        if (label.childElementCount > 0) continue;
        if (!isVisible(label)) continue;
        var parsed = parsePercent(label.textContent);
        if (parsed !== null) return parsed;
      }
    }
    var fallbackNodes = document.querySelectorAll('.vj-6f86217f');
    for (var k = 0; k < fallbackNodes.length; k += 1) {
      if (!isVisible(fallbackNodes[k])) continue;
      var fallback = parsePercent(fallbackNodes[k].textContent);
      if (fallback !== null) return fallback;
    }
    return null;
  }

  function hasConfirmButton(promptEl) {
    var container = promptEl.parentElement;
    for (var depth = 0; depth < 3 && container; depth += 1) {
      var nodes = container.querySelectorAll('div, button, span');
      for (var i = 0; i < nodes.length; i += 1) {
        var node = nodes[i];
        if (node === promptEl || !isVisible(node)) continue;
        if (normText(node.textContent) === '我在') return true;
      }
      container = container.parentElement;
    }
    return false;
  }

  function findModalWrap(el) {
    return el && el.closest ? el.closest('.vj-modal-wrap') : null;
  }

  function isModalLeaving(el) {
    var wrap = findModalWrap(el);
    if (!wrap) return false;
    var cls = String(wrap.className || '');
    if (cls.indexOf('-leave') !== -1) return true;
    var main = wrap.closest && wrap.closest('.vj-modal-main');
    return Boolean(main && String(main.className || '').indexOf('-leave') !== -1);
  }

  function flushLeavingModal(el) {
    var wrap = findModalWrap(el);
    if (!wrap || !isModalLeaving(wrap)) return false;
    try {
      wrap.dispatchEvent(new Event('animationend', { bubbles: true }));
    } catch (err) {
      /* ignore */
    }
    try {
      wrap.dispatchEvent(new Event('webkitAnimationEnd', { bubbles: true }));
    } catch (err) {
      /* ignore */
    }
    return true;
  }

  function detectAlert() {
    var result = { idle: false, conflict: false, conflictText: '' };
    var prompts = document.querySelectorAll('p, [class*="timeout_txt"]');
    for (var i = 0; i < prompts.length; i += 1) {
      var el = prompts[i];
      if (!isVisible(el)) continue;
      var text = normText(el.textContent);
      if (text.indexOf('你还在屏幕前吗') === -1) continue;
      if (!hasConfirmButton(el)) continue;
      if (isModalLeaving(el)) {
        flushLeavingModal(el);
        continue;
      }
      result.idle = true;
      break;
    }
    var ignored = ['确定离开吗', '按顺序学习', '评分'];
    var modals = document.querySelectorAll('.ant-modal-confirm-warning');
    for (var j = 0; j < modals.length; j += 1) {
      var modal = modals[j];
      if (!isVisible(modal)) continue;
      var contentEl = modal.querySelector('.ant-modal-confirm-content');
      var contentText = normText(contentEl && contentEl.textContent);
      var titleEl = modal.querySelector('.ant-modal-confirm-title');
      var titleText = normText(titleEl && titleEl.textContent);
      var fullText = normText(modal.textContent);
      var message =
        contentText ||
        (titleText ? normText(fullText.replace(titleText, '')) : fullText);
      if (!message) continue;
      var skip = false;
      for (var k = 0; k < ignored.length; k += 1) {
        if (message.indexOf(ignored[k]) !== -1) {
          skip = true;
          break;
        }
      }
      if (skip) continue;
      result.conflict = true;
      result.conflictText = message;
      break;
    }
    return result;
  }

  function findConfirmButton() {
    var prompts = document.querySelectorAll('p, [class*="timeout_txt"]');
    for (var i = 0; i < prompts.length; i += 1) {
      var prompt = prompts[i];
      if (!isVisible(prompt)) continue;
      if (normText(prompt.textContent).indexOf('你还在屏幕前吗') === -1) {
        continue;
      }
      var container = prompt.parentElement;
      for (var depth = 0; depth < 5 && container; depth += 1) {
        var preferred = container.querySelectorAll('.timeout_btn, .vj-dc68a6ed');
        for (var p = 0; p < preferred.length; p += 1) {
          if (
            normLabel(preferred[p].textContent) === '我在' &&
            isVisible(preferred[p])
          ) {
            return preferred[p];
          }
        }
        var candidates = container.querySelectorAll('button, div, span');
        var fallback = null;
        for (var c = 0; c < candidates.length; c += 1) {
          var node = candidates[c];
          if (normLabel(node.textContent) !== '我在' || !isVisible(node)) {
            continue;
          }
          if (node.childElementCount === 0) return node;
          if (!fallback) fallback = node;
        }
        if (fallback) return fallback;
        container = container.parentElement;
      }
    }
    return null;
  }

  function clickElement(el) {
    try {
      var win = el.ownerDocument && el.ownerDocument.defaultView;
      if (!win) return false;
      var opts = {
        bubbles: true,
        cancelable: true,
        composed: true,
        view: win,
        button: 0,
      };
      el.dispatchEvent(new win.MouseEvent('mousedown', opts));
      el.dispatchEvent(new win.MouseEvent('mouseup', opts));
      el.dispatchEvent(new win.MouseEvent('click', opts));
      return true;
    } catch (err) {
      try {
        el.click();
        return true;
      } catch (err2) {
        return false;
      }
    }
  }

  function sendActivityKeepAlive(now) {
    if (now - lastKeepAliveAt < KEEP_ALIVE_INTERVAL_MS) return;
    lastKeepAliveAt = now;
    try {
      document.dispatchEvent(
        new MouseEvent('mousedown', {
          bubbles: true,
          cancelable: true,
          view: window,
        }),
      );
    } catch (err) {
      /* ignore */
    }
    try {
      if ('ontouchstart' in window && typeof Event === 'function') {
        document.dispatchEvent(
          new Event('touchstart', { bubbles: true, cancelable: true }),
        );
      }
    } catch (err) {
      /* ignore */
    }
  }

  function restartVideoTiming() {
    var video = document.querySelector('video');
    if (!video || video.ended) return;
    if (video.paused) {
      try {
        if (cfg.muted) video.muted = true;
        var attempt = video.play();
        if (attempt && typeof attempt.catch === 'function') {
          attempt.catch(function () {});
        }
      } catch (err) {
        /* ignore */
      }
      return;
    }
    // 51vj clears its timing chain when the idle modal opens and skips
    // handleTiming(0) for video coursewares on dismiss; a short pause/play
    // cycle triggers handleVideoOnPlay so server progress reporting resumes.
    try {
      video.pause();
      setTimeout(function () {
        if (!cfg.autoPlay || manualPaused || video.ended || !video.paused) {
          return;
        }
        try {
          if (cfg.muted) video.muted = true;
          var retry = video.play();
          if (retry && typeof retry.catch === 'function') {
            retry.catch(function () {});
          }
        } catch (err) {
          /* ignore */
        }
      }, 150);
    } catch (err) {
      /* ignore */
    }
  }

  var TC_PREFIX = 'tcplayer-lpt-';
  var TC_FILE_RE = /\/([0-9a-f]*)(\d{19})\//i;

  function formatTimeLabel(seconds) {
    var total = Math.max(0, Math.floor(seconds));
    var h = Math.floor(total / 3600);
    var m = Math.floor((total % 3600) / 60);
    var s = total % 60;
    var pad = function (n) {
      return n < 10 ? '0' + n : String(n);
    };
    return h > 0 ? h + ':' + pad(m) + ':' + pad(s) : m + ':' + pad(s);
  }

  function parseTimeLabel(label) {
    if (!label) return null;
    var parts = String(label).split(':');
    var nums = [];
    for (var i = 0; i < parts.length; i += 1) {
      var n = Number(parts[i]);
      if (!isFinite(n)) return null;
      nums.push(n);
    }
    if (nums.length === 2) return nums[0] * 60 + nums[1];
    if (nums.length === 3) return nums[0] * 3600 + nums[1] * 60 + nums[2];
    return null;
  }

  function findTcKey(video) {
    if (!video) return null;
    var src = video.currentSrc || video.src || '';
    var m = TC_FILE_RE.exec(src);
    return m ? TC_PREFIX + m[2] : null;
  }

  function readSavedProgress(video) {
    var key = findTcKey(video);
    if (!key) return null;
    var raw = null;
    try {
      raw = window.localStorage.getItem(key);
    } catch (err) {
      return null;
    }
    if (raw === null) return null;
    var seconds = Number(raw);
    if (!isFinite(seconds) || seconds <= 1) return null;
    return { key: key, seconds: seconds };
  }

  function tryResumeFromSaved(video, routeKey) {
    var saved = readSavedProgress(video);
    if (!saved) return false;
    var duration = video.duration;
    if (!isFinite(duration) || duration <= 1) return false;
    if (
      Math.round(saved.seconds) >= Math.round(duration) ||
      saved.seconds >= duration - 1
    ) {
      return false;
    }
    if (Math.abs(video.currentTime - saved.seconds) > 1) {
      try {
        video.currentTime = saved.seconds;
      } catch (err) {
        return false;
      }
    }
    try {
      window.localStorage.setItem(saved.key, String(saved.seconds));
    } catch (err) {
      /* ignore storage failures */
    }
    if (resumedReportedKey !== routeKey) {
      resumedReportedKey = routeKey;
      post({
        kind: 'event',
        event: 'resumed',
        label: formatTimeLabel(saved.seconds),
        href: location.href,
      });
    }
    return true;
  }

  function tryClickContinuePrompt(video, routeKey) {
    var buttons = document.querySelectorAll(
      '.tcp-continue-play-buttom, .tcp-continue-play-tips button',
    );
    for (var i = 0; i < buttons.length; i += 1) {
      var button = buttons[i];
      if (!isVisible(button)) continue;
      var tips = button.closest('.tcp-continue-play-tips');
      if (tips && !isVisible(tips)) continue;
      var timeEl = tips && tips.querySelector('.tcp-time');
      var label = timeEl ? normLabel(timeEl.textContent) : '';
      try {
        button.click();
      } catch (err) {
        continue;
      }
      var saved = video ? readSavedProgress(video) : null;
      var key = video ? findTcKey(video) : null;
      if (key) {
        if (saved) {
          try {
            window.localStorage.setItem(key, String(saved.seconds));
          } catch (err) {
            /* ignore */
          }
        } else {
          var seconds = parseTimeLabel(label);
          if (seconds !== null && seconds > 1) {
            try {
              window.localStorage.setItem(key, String(seconds));
            } catch (err) {
              /* ignore */
            }
          }
        }
      }
      if (resumedReportedKey !== routeKey) {
        resumedReportedKey = routeKey;
        post({
          kind: 'event',
          event: 'resumed',
          label: label || (saved ? formatTimeLabel(saved.seconds) : ''),
          href: location.href,
        });
      }
      return true;
    }
    return false;
  }

  var RECORD_PATHS = [
    '/microinstitute/user-study/record',
    '/microinstitute/courseware-page/record',
    '/microinstitute/project/task/courseware/sync',
  ];

  function noteRecordCall(url) {
    try {
      var text = String(url == null ? '' : url);
      for (var i = 0; i < RECORD_PATHS.length; i += 1) {
        if (text.indexOf(RECORD_PATHS[i]) !== -1) {
          recordTimes.push(Date.now());
          return;
        }
      }
    } catch (err) {
      /* ignore */
    }
  }

  function pruneRecordCalls(now) {
    while (recordTimes.length > 0 && now - recordTimes[0] > 5000) {
      recordTimes.shift();
    }
  }

  (function installRecordMonitor() {
    try {
      var origFetch = window.fetch;
      if (typeof origFetch === 'function') {
        window.fetch = function (input) {
          try {
            noteRecordCall(
              typeof input === 'string' ? input : (input && input.url) || '',
            );
          } catch (err) {
            /* ignore */
          }
          return origFetch.apply(this, arguments);
        };
      }
      var origOpen = XMLHttpRequest.prototype.open;
      XMLHttpRequest.prototype.open = function (method, url) {
        try {
          this.__ilsUrl = url;
        } catch (err) {
          /* ignore */
        }
        return origOpen.apply(this, arguments);
      };
      var origSend = XMLHttpRequest.prototype.send;
      XMLHttpRequest.prototype.send = function () {
        try {
          noteRecordCall(this.__ilsUrl);
        } catch (err) {
          /* ignore */
        }
        return origSend.apply(this, arguments);
      };
      if (typeof PerformanceObserver === 'function') {
        try {
          var observer = new PerformanceObserver(function (list) {
            var entries = list.getEntries();
            for (var i = 0; i < entries.length; i += 1) {
              noteRecordCall(entries[i].name);
            }
          });
          observer.observe({ type: 'resource', buffered: false });
        } catch (err) {
          /* ignore */
        }
      }
    } catch (err) {
      /* Monitoring must never break the page. */
    }
  })();

  function isPlayerArea(target) {
    if (!target || !target.closest) return false;
    if (target.closest('.ant-modal, .timeout_btn, [class*="timeout"]')) {
      return false;
    }
    if (target.tagName === 'VIDEO') return true;
    return Boolean(
      target.closest(
        '.video-js, .vjs-control-bar, .vjs-big-play-button, .vjs-poster, .tcp-continue-play-tips, .tcp-continue-play-buttom',
      ),
    );
  }

  window.addEventListener(
    'pointerdown',
    function (event) {
      if (!event.isTrusted) return;
      lastTrustedPointer = {
        at: Date.now(),
        inPlayer: isPlayerArea(event.target),
      };
    },
    true,
  );

  function notifyRouteChange() {
    if (location.href !== lastHref || (document.title || '') !== lastTitle) {
      if (location.href !== lastHref) {
        lastHref = location.href;
        resetRouteState();
        post({ kind: 'route', href: location.href, title: document.title || '' });
        rescheduleTick();
      }
      lastTitle = document.title || '';
    }
  }

  // Hook SPA navigation APIs for immediate route updates without fast polling.
  (function installHistoryHooks() {
    try {
      ['pushState', 'replaceState'].forEach(function (name) {
        var orig = history[name];
        if (typeof orig !== 'function') return;
        history[name] = function () {
          var ret = orig.apply(this, arguments);
          setTimeout(notifyRouteChange, 0);
          return ret;
        };
      });
      window.addEventListener('popstate', notifyRouteChange);
      window.addEventListener('hashchange', notifyRouteChange);
    } catch (err) {
      /* ignore */
    }
  })();

  function handleLoginPage(now) {
    var path = location.pathname || '';
    if (path.indexOf('pcBrowserWechatLogin') === -1) return;
    if (now - qrClickedAt < 1500) return;
    var button =
      document.getElementById('qrcode-login') || document.getElementById('qrcode');
    if (!button) return;
    qrClickedAt = now;
    if (qrClickReportedHref !== location.href) {
      qrClickReportedHref = location.href;
      post({
        kind: 'event',
        event: 'qr_login_click',
        href: location.href,
        label: button.id || '',
      });
    }
    try {
      button.click();
    } catch (err) {
      /* ignore */
    }
  }

  function resolveInAppUrl(rawUrl) {
    try {
      var u = new URL(String(rawUrl), location.href);
      if (u.protocol !== 'http:' && u.protocol !== 'https:') return null;
      var host = String(u.hostname || '').toLowerCase();
      if (
        host === 'qy.51vj.cn' ||
        host.endsWith('.51vj.cn') ||
        host === 'work.weixin.qq.com' ||
        host.endsWith('.work.weixin.qq.com')
      ) {
        return u.href;
      }
      return null;
    } catch (err) {
      return null;
    }
  }

  function createPendingPopupProxy(origOpen, features) {
    var navigate = function (nextUrl) {
      var raw = String(nextUrl == null ? '' : nextUrl).trim();
      if (!raw || raw === 'about:blank') return;
      var resolved = resolveInAppUrl(raw);
      if (resolved) {
        window.location.assign(resolved);
        return;
      }
      try {
        var parsed = new URL(raw, location.href);
        if (parsed.protocol === 'http:' || parsed.protocol === 'https:') {
          origOpen.call(window, parsed.href, '_blank', features);
        }
      } catch (err) {
        /* ignore invalid redirect URLs */
      }
    };
    var locationProxy = {
      assign: navigate,
      replace: navigate,
      reload: function () {
        window.location.reload();
      },
      toString: function () {
        return 'about:blank';
      },
    };
    Object.defineProperty(locationProxy, 'href', {
      configurable: true,
      enumerable: true,
      get: function () {
        return 'about:blank';
      },
      set: function (value) {
        navigate(value);
      },
    });
    var proxy = {
      closed: false,
      opener: window,
      focus: function () {},
      blur: function () {},
      close: function () {
        this.closed = true;
      },
      postMessage: function () {},
    };
    Object.defineProperty(proxy, 'location', {
      configurable: true,
      enumerable: true,
      get: function () {
        return locationProxy;
      },
      set: function (value) {
        navigate(value);
      },
    });
    return proxy;
  }

  (function installNavigationHooks() {
    try {
      var origOpen = window.open;
      if (typeof origOpen === 'function') {
        window.open = function (url, target, features) {
          var raw = url == null ? '' : String(url).trim();
          if (!raw || raw === 'about:blank') {
            return createPendingPopupProxy(origOpen, features);
          }
          var resolved = resolveInAppUrl(raw);
          if (resolved) {
            window.location.assign(resolved);
            return window;
          }
          return origOpen.apply(this, arguments);
        };
      }
      document.addEventListener(
        'click',
        function (event) {
          if (
            event.defaultPrevented ||
            event.button !== 0 ||
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.altKey
          ) {
            return;
          }
          var targetEl = event.target;
          if (!targetEl || !targetEl.closest) return;
          var link = targetEl.closest('a[href], area[href]');
          if (!link) return;
          var tgt = String(link.getAttribute('target') || '').trim();
          if (!tgt) return;
          var lower = tgt.toLowerCase();
          if (lower === '_self' || lower === '_top' || lower === '_parent') return;
          try {
            if (document.querySelector('iframe[name="' + tgt.replace(/"/g, '\\"') + '"]')) {
              return;
            }
          } catch (err) {
            /* ignore invalid selector characters in target attribute */
          }
          var rawHref = link.getAttribute('href') || link.href;
          var resolved = resolveInAppUrl(rawHref);
          if (!resolved) return;
          event.preventDefault();
          window.location.assign(resolved);
        },
        false,
      );
    } catch (err) {
      /* Navigation hooks must never break the page. */
    }
  })();

  function resetRouteState() {
    manualPaused = false;
    conflictReported = '';
    endedReportedKey = '';
    oneShotPlayedKey = '';
    accessDeniedReportedHref = '';
    loginErrorReportedHref = '';
    qrClickReportedHref = '';
    lastPlayAttemptAt = 0;
    lastBigBtnClickAt = 0;
    lastKeepAliveAt = 0;
    resumedReportedKey = '';
    lastTrustedPointer = null;
    lastStatusSignature = '';
    lastStatusSentAt = 0;
  }

  function ensureVideoListeners(video) {
    if (!video || video === boundVideo) return;
    boundVideo = video;
    var onImmediate = function () {
      var now = Date.now();
      var route = parseRoute(location.href);
      if (route && cfg.autoPlay) {
        maybeReportEnded(route, video, now);
      }
      publishStatusIfChanged(now, true);
    };
    video.addEventListener('play', onImmediate);
    video.addEventListener('pause', onImmediate);
    video.addEventListener('ended', onImmediate);
    video.addEventListener('loadedmetadata', onImmediate);
    video.addEventListener('timeupdate', function () {
      var now = Date.now();
      if (now - lastTimeupdateSentAt < 1000) return;
      lastTimeupdateSentAt = now;
      publishStatusIfChanged(now, false);
    });
  }

  function ensurePlayback(now, route, alert) {
    if (!cfg.autoPlay || !route || alert.conflict || alert.idle) return;
    var video = document.querySelector('video');
    if (!video) {
      var buttons = document.querySelectorAll('.vjs-big-play-button');
      for (var i = 0; i < buttons.length; i += 1) {
        var btn = buttons[i];
        if (btn.closest('.vjs-has-started') || !isVisible(btn)) continue;
        if (now - lastBigBtnClickAt < 1500) return;
        lastBigBtnClickAt = now;
        try {
          btn.click();
        } catch (err) {
          /* ignore */
        }
        return;
      }
      return;
    }

    ensureVideoListeners(video);
    if (video.ended) return;

    if (video.paused) {
      if (manualPaused) return;
      if (
        lastTrustedPointer &&
        now - lastTrustedPointer.at < 1500 &&
        lastTrustedPointer.inPlayer
      ) {
        manualPaused = true;
        lastTrustedPointer = null;
        post({
          kind: 'event',
          event: 'manual_pause',
          href: location.href,
          routeKey: route.routeKey,
        });
        publishStatusIfChanged(now, true);
        return;
      }
      if (now - lastPlayAttemptAt < 900) return;
      lastPlayAttemptAt = now;
      try {
        if (cfg.muted) video.muted = true;
      } catch (err) {
        /* ignore */
      }
      var attempt;
      try {
        attempt = video.play();
      } catch (err) {
        reportBlocked(now, err);
        return;
      }
      if (attempt && typeof attempt.catch === 'function') {
        attempt.catch(function (err) {
          reportBlocked(now, err);
        });
      }
      return;
    }

    manualPaused = false;
    if (video.readyState >= 1 && resumedReportedKey !== route.routeKey) {
      if (!tryResumeFromSaved(video, route.routeKey)) {
        tryClickContinuePrompt(video, route.routeKey);
      }
    }
  }

  function reportBlocked(now, err) {
    if (err && err.name === 'AbortError') return;
    if (now - lastBlockedReportAt < 5000) return;
    lastBlockedReportAt = now;
    post({
      kind: 'event',
      event: 'play_blocked',
      message: String((err && (err.name || err.message)) || err || 'blocked'),
      href: location.href,
    });
  }

  function maybeReportEnded(route, video, now) {
    if (!route || !video || !video.ended) return;
    var key = route.routeKey + ':' + Math.floor(now / 4000);
    if (endedReportedKey === key) return;
    endedReportedKey = key;
    post({
      kind: 'event',
      event: 'ended',
      routeKey: route.routeKey,
      percent: readPercent(),
      href: location.href,
    });
  }

  function buildStatus(now) {
    pruneRecordCalls(now);
    var route = parseRoute(location.href);
    var alert = detectAlert();
    var video = document.querySelector('video');
    if (video) ensureVideoListeners(video);
    var percent = route ? readPercent() : null;
    var identity = extractIdentity(now);
    return {
      kind: 'status',
      href: location.href,
      title: document.title || '',
      route: route,
      identity: identity,
      video: video
        ? {
            exists: true,
            paused: video.paused,
            ended: video.ended,
            muted: video.muted,
            currentTime: isFinite(video.currentTime) ? video.currentTime : 0,
            duration: isFinite(video.duration) ? video.duration : 0,
            readyState: video.readyState,
          }
        : { exists: false },
      percent: percent,
      idleCheck: alert.idle,
      conflict: alert.conflict,
      conflictText: alert.conflictText,
      manualPaused: manualPaused,
      recordCalls5s: recordTimes.length,
    };
  }

  function statusSignature(status) {
    var v = status.video || {};
    var id = status.identity || {};
    return [
      status.href,
      status.title,
      status.route ? status.route.routeKey : '',
      id.displayName || '',
      id.department || '',
      v.exists ? '1' : '0',
      v.paused ? '1' : '0',
      v.ended ? '1' : '0',
      Math.floor(v.currentTime || 0),
      Math.floor(v.duration || 0),
      status.percent == null ? '' : status.percent,
      status.idleCheck ? '1' : '0',
      status.manualPaused ? '1' : '0',
      status.recordCalls5s >= 10 ? status.recordCalls5s : 'ok',
    ].join('|');
  }

  function publishStatusIfChanged(now, force) {
    try {
      var status = buildStatus(now);
      var sig = statusSignature(status);
      var heartbeatDue = Boolean(status.route) && now - lastStatusSentAt >= 5000;
      if (force || sig !== lastStatusSignature || heartbeatDue) {
        lastStatusSignature = sig;
        lastStatusSentAt = now;
        post(status);
      }
    } catch (err) {
      /* ignore */
    }
  }

  var identityCache = { at: 0, value: null };

  function cleanIdentityText(raw) {
    return String(raw == null ? '' : raw)
      .replace(/\s+/g, ' ')
      .trim();
  }

  function extractIdentityFromDom(openUserId) {
    var trimmed = String(openUserId || '').trim();
    if (!trimmed) return null;
    var nodes = document.querySelectorAll('ww-open-data[type="userName"]');
    for (var i = 0; i < nodes.length; i += 1) {
      var node = nodes[i];
      if (node.getAttribute('openid') !== trimmed) continue;
      var displayName = cleanIdentityText(node.textContent);
      if (!displayName) continue;
      var department = '';
      var scope = node.closest('section, header, div, li') || node.parentElement;
      if (scope) {
        var deptNode = scope.querySelector('ww-open-data[type="departmentName"]');
        department = cleanIdentityText(deptNode && deptNode.textContent);
      }
      if (!department) {
        var sibling = node.parentElement && node.parentElement.nextElementSibling;
        var siblingDept =
          sibling && sibling.querySelector('ww-open-data[type="departmentName"]');
        department = cleanIdentityText(siblingDept && siblingDept.textContent);
      }
      return { displayName: displayName, department: department };
    }
    var suffix = trimmed.slice(-4);
    if (suffix.length === 4) {
      var candidates = document.querySelectorAll('span, div, p, li');
      for (var j = 0; j < candidates.length; j += 1) {
        var el = candidates[j];
        if (el.childElementCount > 0) continue;
        var text = cleanIdentityText(el.textContent);
        if (text.length > 4 && text.length <= 24 && text.slice(-4) === suffix) {
          var name = text.slice(0, -4).trim();
          if (name.length > 0 && name.indexOf(' ') === -1) {
            return { displayName: name, department: '' };
          }
        }
      }
    }
    return null;
  }

  function extractIdentity(now) {
    if (!cfg.openUserId) return identityCache.value;
    if (now - identityCache.at < 4000) return identityCache.value;
    identityCache.at = now;
    try {
      identityCache.value = extractIdentityFromDom(cfg.openUserId);
    } catch (err) {
      identityCache.value = null;
    }
    return identityCache.value;
  }

  function ensureOneShotPlayback(now, route, alert) {
    if (
      cfg.autoPlay ||
      !cfg.oneShotPlay ||
      !route ||
      oneShotPlayedKey === route.routeKey ||
      alert.conflict ||
      alert.idle
    ) {
      return;
    }
    var video = document.querySelector('video');
    if (!video) {
      var buttons = document.querySelectorAll('.vjs-big-play-button');
      for (var i = 0; i < buttons.length; i += 1) {
        var btn = buttons[i];
        if (btn.closest('.vjs-has-started') || !isVisible(btn)) continue;
        if (now - lastBigBtnClickAt < 1500) return;
        lastBigBtnClickAt = now;
        try {
          btn.click();
        } catch (err) {
          /* ignore */
        }
        return;
      }
      return;
    }

    ensureVideoListeners(video);
    if (!video.paused) {
      oneShotPlayedKey = route.routeKey;
      return;
    }
    if (
      lastTrustedPointer &&
      now - lastTrustedPointer.at < 1500 &&
      lastTrustedPointer.inPlayer
    ) {
      oneShotPlayedKey = route.routeKey;
      return;
    }
    if (now - lastPlayAttemptAt < 900) return;
    lastPlayAttemptAt = now;
    var attempt;
    try {
      attempt = video.play();
    } catch (err) {
      reportBlocked(now, err);
      return;
    }
    if (attempt && typeof attempt.then === 'function') {
      attempt
        .then(function () {
          oneShotPlayedKey = route.routeKey;
        })
        .catch(function (err) {
          if (err && err.name === 'NotAllowedError') {
            try {
              video.muted = true;
              var retry = video.play();
              if (retry && typeof retry.catch === 'function') {
                retry.catch(function (retryErr) {
                  reportBlocked(Date.now(), retryErr);
                });
              }
              oneShotPlayedKey = route.routeKey;
              return;
            } catch (retryErr) {
              reportBlocked(Date.now(), retryErr);
              return;
            }
          }
          reportBlocked(Date.now(), err);
        });
    }
  }

  function detectAccessDenied() {
    if (location.hostname !== 'qy.51vj.cn') return;
    if (document.querySelector('video')) return;
    if (accessDeniedReportedHref === location.href) return;
    var bodyText = normText(document.body && document.body.innerText);
    if (!bodyText) return;
    if (
      bodyText.indexOf('无权访问') !== -1 &&
      (bodyText.indexOf('微加通讯录') !== -1 || bodyText.indexOf('同步成员') !== -1)
    ) {
      accessDeniedReportedHref = location.href;
      post({
        kind: 'event',
        event: 'access_denied',
        href: location.href,
        message: '页面提示「无权访问」（您的信息不在微加通讯录）',
      });
    }
  }

  function detectLoginError() {
    var host = String(location.hostname || '').toLowerCase();
    if (host !== 'qy.51vj.cn' && host.slice(-8) !== '.51vj.cn') return;
    if (document.querySelector('video')) return;
    if (loginErrorReportedHref === location.href) return;
    var bodyText = normText(document.body && document.body.innerText);
    if (!bodyText) return;
    if (
      bodyText.indexOf('登录失败，请重试或联系管理员') !== -1 ||
      (bodyText.indexOf('登录失败') !== -1 && bodyText.indexOf('联系管理员') !== -1)
    ) {
      loginErrorReportedHref = location.href;
      post({
        kind: 'event',
        event: 'login_error',
        href: location.href,
        message: bodyText.slice(0, 120),
      });
    }
  }

  function currentTickIntervalMs() {
    var route = parseRoute(location.href);
    if (
      route &&
      (cfg.autoPlay || (cfg.oneShotPlay && oneShotPlayedKey !== route.routeKey))
    ) {
      return 500;
    }
    return 2000;
  }

  function rescheduleTick() {
    if (tickTimer !== null) {
      clearInterval(tickTimer);
    }
    tickTimer = setInterval(tick, currentTickIntervalMs());
  }

  function tick() {
    var now = Date.now();
    try {
      handleLoginPage(now);
      notifyRouteChange();
      var route = parseRoute(location.href);
      var alert = detectAlert();
      var idleManaged = Boolean(cfg.autoPlay || cfg.oneShotPlay);

      if (
        alert.idle &&
        idleManaged &&
        now - lastIdleClickAt >= IDLE_CLICK_COOLDOWN_MS
      ) {
        var confirm = findConfirmButton();
        if (confirm && clickElement(confirm)) {
          lastIdleClickAt = now;
          lastKeepAliveAt = now;
          (function (el) {
            setTimeout(function () {
              flushLeavingModal(el);
              if (cfg.autoPlay && !detectAlert().idle) {
                restartVideoTiming();
              }
            }, 400);
          })(confirm);
          post({
            kind: 'event',
            event: 'idle_confirm',
            href: location.href,
            routeKey: route ? route.routeKey : '',
          });
        }
      }

      if (alert.conflict && cfg.autoPlay && route) {
        if (conflictReported !== alert.conflictText) {
          conflictReported = alert.conflictText;
          post({
            kind: 'event',
            event: 'conflict',
            message: alert.conflictText,
            href: location.href,
            routeKey: route.routeKey,
          });
        }
      }

      var video = document.querySelector('video');
      if (route && cfg.autoPlay) {
        ensurePlayback(now, route, alert);
        maybeReportEnded(route, video, now);
      } else if (route && cfg.oneShotPlay) {
        ensureOneShotPlayback(now, route, alert);
      }
      if (
        route &&
        idleManaged &&
        !alert.idle &&
        !alert.conflict &&
        video &&
        !video.paused &&
        !video.ended
      ) {
        sendActivityKeepAlive(now);
      }
      detectAccessDenied();
      detectLoginError();
      publishStatusIfChanged(now, false);
    } catch (err) {
      /* Never let a DOM race kill the controller loop. */
    }
  }

  function isLoginHtml(text) {
    var lower = String(text || '').toLowerCase();
    return (
      lower.indexOf('pcbrowserwechatlogin') !== -1 ||
      lower.indexOf('qrcode-login') !== -1 ||
      lower.indexOf('wwopen/sso/qrconnect') !== -1
    );
  }

  function safeUrlSummary(raw) {
    try {
      var parsed = new URL(String(raw || ''));
      return parsed.host + parsed.pathname;
    } catch (err) {
      return '';
    }
  }

  var apiSeq = 0;

  window.__ILS_AGENT__ = {
    setConfig: function (next) {
      var prevAuto = cfg.autoPlay;
      var prevOneShot = cfg.oneShotPlay;
      if (next && typeof next.autoPlay === 'boolean') {
        cfg.autoPlay = next.autoPlay;
      }
      if (next && typeof next.oneShotPlay === 'boolean') {
        cfg.oneShotPlay = next.oneShotPlay;
      }
      if (next && typeof next.muted === 'boolean') {
        cfg.muted = next.muted;
      }
      if (next && typeof next.openUserId === 'string') {
        if (cfg.openUserId !== next.openUserId) {
          cfg.openUserId = next.openUserId;
          identityCache.at = 0;
        }
      }
      if (
        next &&
        next.oneShotPlay === true &&
        (!prevOneShot || next.resetOneShot === true)
      ) {
        oneShotPlayedKey = '';
        lastPlayAttemptAt = 0;
        lastKeepAliveAt = 0;
      }
      if (prevAuto && !cfg.autoPlay && (!next || next.pauseVideo !== false)) {
        var video = document.querySelector('video');
        if (video && !video.paused) {
          try {
            video.pause();
          } catch (err) {
            /* ignore */
          }
        }
        manualPaused = false;
      }
      if (!prevAuto && cfg.autoPlay) {
        resetRouteState();
        lastPlayAttemptAt = 0;
      }
      rescheduleTick();
    },
    replay: function () {
      if (!cfg.autoPlay) return false;
      var alert = detectAlert();
      if (alert.conflict || alert.idle) return false;
      var video = document.querySelector('video');
      if (!video) return false;
      if (!video.paused && !video.ended) return true;
      manualPaused = false;
      try {
        video.currentTime = 0;
      } catch (err) {
        /* ignore */
      }
      try {
        if (cfg.muted) video.muted = true;
      } catch (err) {
        /* ignore */
      }
      try {
        var promise = video.play();
        if (promise && typeof promise.catch === 'function') {
          promise.catch(function () {});
        }
      } catch (err) {
        return false;
      }
      endedReportedKey = '';
      return true;
    },
    resume: function () {
      manualPaused = false;
      lastTrustedPointer = null;
      return true;
    },
    api: function (id, url) {
      apiSeq += 1;
      var requestId = id != null ? id : 'auto-' + apiSeq;
      if (typeof id === 'number') {
        post({ kind: 'apiAck', id: id });
      }
      var controller = null;
      var timer = null;
      try {
        controller = new AbortController();
        timer = setTimeout(function () {
          try {
            controller.abort();
          } catch (err) {
            /* ignore */
          }
        }, 20000);
      } catch (err) {
        controller = null;
      }
      var options = {
        method: 'GET',
        credentials: 'include',
        headers: { Accept: 'application/json, text/plain, */*' },
      };
      if (controller) options.signal = controller.signal;
      fetch(url, options)
        .then(function (response) {
          var finalUrl = response.url || '';
          var finalSummary = safeUrlSummary(finalUrl);
          if (finalUrl && finalUrl.indexOf('https://qy.51vj.cn') !== 0) {
            var authErr = new Error(
              finalSummary
                ? '登录态已失效，请求被重定向至 ' + finalSummary
                : '登录态已失效，请重新扫码登录',
            );
            authErr.ilsKind = 'auth';
            throw authErr;
          }
          if (response.status === 401 || response.status === 403) {
            var statusErr = new Error('尚未登录或会话已过期（HTTP ' + response.status + '）');
            statusErr.ilsKind = 'auth';
            throw statusErr;
          }
          if (response.status >= 500) {
            var serverErr = new Error('服务端暂时异常 HTTP ' + response.status);
            serverErr.ilsKind = 'network';
            throw serverErr;
          }
          if (!response.ok) {
            var httpErr = new Error('接口返回异常状态码 HTTP ' + response.status);
            httpErr.ilsKind = 'network';
            throw httpErr;
          }
          var contentType = response.headers.get('content-type') || '';
          if (contentType.indexOf('text/html') !== -1) {
            return response.text().then(function (bodyText) {
              var loginHtml = isLoginHtml(bodyText);
              var htmlMessage = loginHtml
                ? '接口返回登录页而非数据'
                : '接口返回异常 HTML 响应（HTTP ' + response.status + '）';
              if (finalSummary) {
                htmlMessage += '：' + finalSummary;
              }
              var htmlErr = new Error(htmlMessage);
              htmlErr.ilsKind = loginHtml ? 'auth' : 'network';
              throw htmlErr;
            });
          }
          return response.json().catch(function () {
            var parseErr = new Error('响应 JSON 解析失败');
            parseErr.ilsKind = 'network';
            throw parseErr;
          });
        })
        .then(function (data) {
          if (timer) clearTimeout(timer);
          post({ kind: 'apiResult', id: requestId, ok: true, data: data });
        })
        .catch(function (err) {
          if (timer) clearTimeout(timer);
          var kind = (err && err.ilsKind) || 'network';
          var message = (err && err.message) || '请求失败';
          if (err && err.name === 'AbortError') {
            kind = 'timeout';
            message = '请求超时';
          }
          post({
            kind: 'apiResult',
            id: requestId,
            ok: false,
            errorKind: kind,
            message: message,
          });
        });
    },
    state: function () {
      return buildStatus(Date.now());
    },
    ping: function () {
      post({ kind: 'pong' });
    },
  };

  window.__ILS_AGENT__.setConfig({ autoPlay: false, muted: true });
  post({ kind: 'hello', href: location.href, title: document.title || '' });
  publishStatusIfChanged(Date.now(), true);
})();
