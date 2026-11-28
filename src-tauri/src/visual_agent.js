window.__open_browser_action_status = { done: false, ok: false, error: null };
(async () => {
  try {
    const action = __ACTION_JSON__;
    const fast = __FAST_BOOL__;

    const STYLE_ID = '__open_browser_visual_styles';
    try {
      if (!document.getElementById(STYLE_ID)) {
        const style = document.createElement('style');
        style.id = STYLE_ID;
        style.textContent = `
          #__open_browser_cursor {
            position: fixed;
            top: 0;
            left: 0;
            width: 28px;
            height: 28px;
            pointer-events: none !important;
            z-index: 2147483647 !important;
            opacity: 0;
            transform: translate(-100px, -100px);
            will-change: transform, opacity;
            transition: opacity 0.35s ease;
          }
          #__open_browser_cursor.ob-visible {
            opacity: 1 !important;
          }
          .ob-cursor-inner {
            position: relative;
            width: 100%;
            height: 100%;
            transform-origin: 3px 2px;
            will-change: transform;
          }
          .ob-cursor-svg {
            width: 24px;
            height: 24px;
            filter: drop-shadow(0 2px 6px rgba(0, 0, 0, 0.45));
          }
          .ob-cursor-path {
            fill: var(--ob-cursor-fill, #0b0d12);
            stroke: var(--ob-cursor-stroke, #ffffff);
          }
          .ob-cursor-badge {
            position: absolute;
            left: 22px;
            top: 13px;
            background: var(--ob-badge-bg, rgba(11, 13, 18, 0.94));
            backdrop-filter: blur(8px);
            border: 1px solid var(--ob-badge-border, rgba(255, 255, 255, 0.28));
            color: var(--ob-badge-fg, #f8fafc);
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            font-size: 11px;
            font-weight: 600;
            padding: 3px 9px;
            border-radius: 6px;
            white-space: nowrap;
            box-shadow: 0 4px 14px rgba(0, 0, 0, 0.35);
            pointer-events: none !important;
            line-height: 1.3;
            opacity: 0;
            transform: translateY(4px);
            transition: opacity 0.16s ease, transform 0.16s cubic-bezier(0.18, 0.89, 0.32, 1.2);
            display: none;
          }
          .ob-cursor-badge.ob-badge-show {
            display: block !important;
            opacity: 1 !important;
            transform: translateY(0) !important;
          }
          .ob-click-ripple {
            position: fixed;
            width: 22px;
            height: 22px;
            border-radius: 50%;
            pointer-events: none !important;
            z-index: 2147483646 !important;
            border: 2.5px solid var(--ob-ripple-color, #0b0d12);
            background: radial-gradient(circle, var(--ob-ripple-glow, rgba(11, 13, 18, 0.25)) 0%, transparent 72%);
            box-shadow: 0 0 0 2px var(--ob-ripple-halo, rgba(255, 255, 255, 0.9)), 0 0 12px var(--ob-ripple-glow, rgba(11, 13, 18, 0.35));
            transform: translate(-50%, -50%) scale(0.25);
            opacity: 1;
            transition: transform 0.52s cubic-bezier(0.1, 0.82, 0.25, 1), opacity 0.52s ease-out;
            will-change: transform, opacity;
          }
          .ob-click-ripple.ob-ripple-expand {
            transform: translate(-50%, -50%) scale(3.6) !important;
            opacity: 0 !important;
          }
          .ob-cursor-trail {
            position: fixed;
            width: 6px;
            height: 6px;
            border-radius: 50%;
            pointer-events: none !important;
            z-index: 2147483645 !important;
            background: var(--ob-ripple-color, #0b0d12);
            box-shadow: 0 0 0 1px var(--ob-ripple-halo, rgba(255, 255, 255, 0.65));
            transform: translate(-50%, -50%) scale(1);
            opacity: 0.55;
            transition: transform 0.3s ease-out, opacity 0.3s ease-out;
            will-change: transform, opacity;
          }
          .ob-cursor-trail.ob-trail-fade {
            transform: translate(-50%, -50%) scale(0.15) !important;
            opacity: 0 !important;
          }
          .ob-element-highlight {
            outline: 2px solid var(--ob-ripple-color, #0b0d12) !important;
            outline-offset: 3px !important;
            box-shadow: 0 0 0 4px var(--ob-ripple-halo, rgba(255, 255, 255, 0.5)) !important;
            transition: outline 0.15s ease, box-shadow 0.15s ease !important;
          }
        `;
        (document.head || document.documentElement)?.appendChild(style);
      }
    } catch (_) {}

    let cursor = document.getElementById('__open_browser_cursor');
    let inner = null;
    let badge = null;

    try {
      if (!cursor) {
        cursor = document.createElement('div');
        cursor.id = '__open_browser_cursor';

        const innerDiv = document.createElement('div');
        innerDiv.className = 'ob-cursor-inner';

        const svgNs = 'http://www.w3.org/2000/svg';
        const svg = document.createElementNS(svgNs, 'svg');
        svg.setAttribute('class', 'ob-cursor-svg');
        svg.setAttribute('viewBox', '0 0 24 24');
        svg.setAttribute('fill', 'none');

        const path = document.createElementNS(svgNs, 'path');
        path.setAttribute('class', 'ob-cursor-path');
        path.setAttribute('d', 'M3 2L3 18.5L7.2 14.3L11.5 22L13.8 20.7L9.5 13.2L15.5 13.2L3 2Z');
        path.setAttribute('stroke-width', '1.8');
        path.setAttribute('stroke-linejoin', 'round');

        svg.appendChild(path);

        const badgeDiv = document.createElement('div');
        badgeDiv.id = '__open_browser_cursor_badge';
        badgeDiv.className = 'ob-cursor-badge';

        innerDiv.appendChild(svg);
        innerDiv.appendChild(badgeDiv);
        cursor.appendChild(innerDiv);

        (document.body || document.documentElement)?.appendChild(cursor);
      }
      inner = cursor?.querySelector('.ob-cursor-inner') || null;
      badge = cursor?.querySelector('#__open_browser_cursor_badge') || null;
    } catch (_) {}

    try {
      const parseRgb = (c) => {
        const m = String(c || '').match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?/i);
        if (!m) return null;
        if (m[4] !== undefined && Number(m[4]) === 0) return null;
        return [Number(m[1]), Number(m[2]), Number(m[3])];
      };
      const bgRgb = (document.body && parseRgb(getComputedStyle(document.body).backgroundColor))
        || (document.documentElement && parseRgb(getComputedStyle(document.documentElement).backgroundColor));
      const darkPage = bgRgb
        ? ((0.2126 * bgRgb[0] + 0.7152 * bgRgb[1] + 0.0722 * bgRgb[2]) / 255) < 0.45
        : Boolean(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
      const rootStyle = document.documentElement?.style;
      if (rootStyle) {
        rootStyle.setProperty('--ob-cursor-fill', darkPage ? '#f8fafc' : '#0b0d12');
        rootStyle.setProperty('--ob-cursor-stroke', darkPage ? '#0b0d12' : '#ffffff');
        rootStyle.setProperty('--ob-ripple-color', darkPage ? '#f8fafc' : '#0b0d12');
        rootStyle.setProperty('--ob-ripple-glow', darkPage ? 'rgba(248, 250, 252, 0.28)' : 'rgba(11, 13, 18, 0.25)');
        rootStyle.setProperty('--ob-ripple-halo', darkPage ? 'rgba(11, 13, 18, 0.75)' : 'rgba(255, 255, 255, 0.8)');
        rootStyle.setProperty('--ob-badge-bg', darkPage ? 'rgba(248, 250, 252, 0.95)' : 'rgba(11, 13, 18, 0.94)');
        rootStyle.setProperty('--ob-badge-fg', darkPage ? '#0b0d12' : '#f8fafc');
        rootStyle.setProperty('--ob-badge-border', darkPage ? 'rgba(11, 13, 18, 0.28)' : 'rgba(255, 255, 255, 0.24)');
      }
    } catch (_) {}

    const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

    const waitForScrollSettle = (el, maxWaitMs = 750) => {
      if (document.hidden) return wait(150);
      return new Promise((resolve) => {
        let settled = false;
        const finish = () => {
          if (settled) return;
          settled = true;
          resolve();
        };
        const safetyTimer = setTimeout(finish, maxWaitMs + 50);
        const startTime = performance.now();
        let lastScrollX = window.scrollX;
        let lastScrollY = window.scrollY;
        const initRect = el ? el.getBoundingClientRect() : null;
        let lastTop = initRect ? initRect.top : 0;
        let lastLeft = initRect ? initRect.left : 0;
        let stableFrames = 0;

        const tick = (now) => {
          if (settled) return;
          if (document.hidden || now - startTime >= maxWaitMs) {
            clearTimeout(safetyTimer);
            finish();
            return;
          }
          const sx = window.scrollX;
          const sy = window.scrollY;
          const rect = el ? el.getBoundingClientRect() : null;
          const top = rect ? rect.top : 0;
          const left = rect ? rect.left : 0;
          const moved = Math.abs(sx - lastScrollX) > 0.5
            || Math.abs(sy - lastScrollY) > 0.5
            || Math.abs(top - lastTop) > 0.5
            || Math.abs(left - lastLeft) > 0.5;
          lastScrollX = sx;
          lastScrollY = sy;
          lastTop = top;
          lastLeft = left;
          if (!moved && (now - startTime) >= 80) {
            stableFrames += 1;
            if (stableFrames >= 3) {
              clearTimeout(safetyTimer);
              finish();
              return;
            }
          } else {
            stableFrames = 0;
          }
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
      });
    };

    const state = window.__openBrowserCursorState = window.__openBrowserCursorState || {
      x: null,
      y: null,
      fadeTimer: null
    };

    const triggerRipple = (x, y) => {
      try {
        const ripple = document.createElement('div');
        ripple.className = 'ob-click-ripple';
        ripple.style.left = x + 'px';
        ripple.style.top = y + 'px';
        (document.body || document.documentElement)?.appendChild(ripple);
        requestAnimationFrame(() => {
          ripple.classList.add('ob-ripple-expand');
        });
        setTimeout(() => ripple.remove(), 420);
      } catch (_) {}
    };

    const spawnTrail = (x, y) => {
      if (fast) return;
      try {
        const trail = document.createElement('div');
        trail.className = 'ob-cursor-trail';
        trail.style.left = x + 'px';
        trail.style.top = y + 'px';
        (document.body || document.documentElement)?.appendChild(trail);
        requestAnimationFrame(() => {
          trail.classList.add('ob-trail-fade');
        });
        setTimeout(() => trail.remove(), 320);
      } catch (_) {}
    };

    const showBadge = (text) => {
      if (fast || !badge) return;
      badge.textContent = text;
      badge.style.display = 'block';
      requestAnimationFrame(() => {
        badge.classList.add('ob-badge-show');
      });
    };

    const hideBadge = () => {
      if (!badge) return;
      badge.classList.remove('ob-badge-show');
      setTimeout(() => {
        if (!badge.classList.contains('ob-badge-show')) {
          badge.style.display = 'none';
        }
      }, 160);
    };

    // Smooth Bezier curved flight with banking tilt and particle trail
    const moveCursorTo = async (targetX, targetY, badgeText) => {
      if (fast || !cursor) return;

      clearTimeout(state.fadeTimer);

      const hasPrevPos = Number.isFinite(state.x) && Number.isFinite(state.y);
      let startX = hasPrevPos ? state.x : Math.max(30, Math.min(window.innerWidth - 30, window.innerWidth * 0.18));
      let startY = hasPrevPos ? state.y : Math.max(30, Math.min(window.innerHeight - 30, window.innerHeight * 0.78));

      const dx = targetX - startX;
      const dy = targetY - startY;
      const dist = Math.hypot(dx, dy);

      cursor.classList.add('ob-visible');
      if (!hasPrevPos) {
        cursor.style.transform = `translate(${startX}px, ${startY}px)`;
        cursor.style.opacity = '0';
      }

      showBadge(badgeText);

      if (!document.hidden && dist > 4) {
        const midX = (startX + targetX) / 2;
        const midY = (startY + targetY) / 2;
        const nx = -dy / dist;
        const ny = dx / dist;
        const arcSign = ((dx * dy) >= 0) ? -1 : 1;
        const arcMag = Math.min(85, Math.max(16, dist * 0.18)) * arcSign;
        const ctrlX = midX + nx * arcMag;
        const ctrlY = midY + ny * arcMag;

        const duration = Math.min(520, Math.max(220, Math.round(160 + Math.sqrt(dist) * 14)));
        const startTime = performance.now();
        let lastTrailTime = 0;

        await new Promise((resolve) => {
          let settled = false;
          const finish = () => {
            if (settled) return;
            settled = true;
            resolve();
          };
          // Safety fallback so rAF suspension in occluded/background windows never hangs actions
          const safetyTimer = setTimeout(finish, duration + 150);

          const stepFrame = (now) => {
            if (settled) return;
            if (document.hidden) {
              clearTimeout(safetyTimer);
              finish();
              return;
            }
            const elapsed = now - startTime;
            const progress = Math.min(1, elapsed / duration);

            const ease = progress < 0.5
              ? 4 * progress * progress * progress
              : 1 - Math.pow(-2 * progress + 2, 3) / 2;

            const inv = 1 - ease;
            const curX = inv * inv * startX + 2 * inv * ease * ctrlX + ease * ease * targetX;
            const curY = inv * inv * startY + 2 * inv * ease * ctrlY + ease * ease * targetY;

            if (!hasPrevPos && progress < 0.25) {
              cursor.style.opacity = String(progress / 0.25);
            } else {
              cursor.style.opacity = '1';
            }

            const tx = 2 * inv * (ctrlX - startX) + 2 * ease * (targetX - ctrlX);
            const ty = 2 * inv * (ctrlY - startY) + 2 * ease * (targetY - ctrlY);
            const tMag = Math.hypot(tx, ty) || 1;
            const bankAngle = (tx / tMag) * 14 * (1 - ease);

            cursor.style.transform = `translate(${curX.toFixed(1)}px, ${curY.toFixed(1)}px)`;
            if (inner) {
              inner.style.transform = `rotate(${bankAngle.toFixed(1)}deg)`;
            }

            if (dist > 50 && progress < 0.94 && (now - lastTrailTime) > 34) {
              lastTrailTime = now;
              spawnTrail(curX, curY);
            }

            if (progress < 1) {
              requestAnimationFrame(stepFrame);
            } else {
              clearTimeout(safetyTimer);
              finish();
            }
          };
          requestAnimationFrame(stepFrame);
        });
      }

      cursor.style.transform = `translate(${targetX}px, ${targetY}px)`;
      cursor.style.opacity = '1';
      if (inner) inner.style.transform = 'rotate(0deg) scale(1)';
      state.x = targetX;
      state.y = targetY;
      await wait(50);
    };

    const scheduleFadeout = () => {
      clearTimeout(state.fadeTimer);
      state.fadeTimer = setTimeout(() => {
        if (cursor) {
          cursor.style.opacity = '0';
          setTimeout(() => {
            cursor.classList.remove('ob-visible');
          }, 360);
        }
      }, 30000);
    };

    const getElementLabel = (el) => {
      const text = el.getAttribute('aria-label') || el.innerText || el.value || el.placeholder || el.name || el.id || '';
      const clean = text.replace(/\s+/g, ' ').trim();
      return clean.length > 18 ? clean.slice(0, 16) + '…' : clean;
    };

    const isElementVisible = (candidate) => {
      if (!candidate || !candidate.isConnected) return false;
      const style = window.getComputedStyle(candidate);
      if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false;
      const r = candidate.getBoundingClientRect();
      return r.width > 0 && r.height > 0;
    };

    const findElementByText = (rawText) => {
      const needle = String(rawText || '').replace(/\s+/g, ' ').trim();
      if (!needle) return null;
      const needleLower = needle.toLowerCase();
      const skipTags = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'SVG', 'PATH']);
      const exactMatches = [];
      const partialMatches = [];
      const nodes = document.body ? document.body.querySelectorAll('*') : [];
      for (const node of nodes) {
        if (skipTags.has(node.tagName)) continue;
        if (typeof node.className === 'string' && node.className.includes('ob-')) continue;
        if (!isElementVisible(node)) continue;
        const text = (node.innerText ?? node.textContent ?? '').replace(/\s+/g, ' ').trim();
        if (!text) continue;
        if (text === needle || text.toLowerCase() === needleLower) {
          exactMatches.push(node);
        } else if (text.toLowerCase().includes(needleLower)) {
          partialMatches.push(node);
        }
      }
      const pickDeepest = (list) => {
        for (let i = list.length - 1; i >= 0; i -= 1) {
          const candidate = list[i];
          if (!list.some((other) => other !== candidate && candidate.contains(other))) {
            return candidate;
          }
        }
        return list[0] || null;
      };
      return pickDeepest(exactMatches) || pickDeepest(partialMatches);
    };

    // Execute action with full visual flair
    if (action.type === 'click') {
      const hasCoords = typeof action.x === 'number' && typeof action.y === 'number';
      let el = null;
      let resolvedByCoordsOnly = false;

      if (action.ref) {
        el = window.__openBrowserAgentRefs?.get(action.ref) || null;
      } else if (action.selector) {
        const matches = Array.from(document.querySelectorAll(action.selector));
        el = matches.find(isElementVisible) || matches[0] || null;
      } else if (action.text) {
        el = findElementByText(action.text);
      } else if (hasCoords) {
        el = document.elementFromPoint(action.x, action.y);
        resolvedByCoordsOnly = true;
      }

      if (!el?.isConnected) {
        throw new Error('Elemento no encontrado o desconectado; verifica el ref, selector, texto o coordenadas.');
      }

      const rect = el.getBoundingClientRect();
      const isOffscreen = rect.top < 0 || rect.bottom > window.innerHeight || rect.left < 0 || rect.right > window.innerWidth;
      if (isOffscreen && !resolvedByCoordsOnly) {
        el.scrollIntoView({ behavior: fast ? 'auto' : 'smooth', block: 'center', inline: 'nearest' });
        if (!fast) await waitForScrollSettle(el);
      }

      // If el contains a specific text element (like .chapter-item-headtitle, title, or inner text container),
      // target the text itself directly so the cursor clicks precisely on the words.
      let targetForClick = el;
      let targetRect = el.getBoundingClientRect();

      if (!hasCoords) {
        const textChild = el.querySelector('.chapter-item-headtitle, [class*="headtitle"], [class*="title"], [class*="name"], [class*="label"], span, strong, b, h1, h2, h3, h4, h5, h6');
        if (textChild) {
          const tr = textChild.getBoundingClientRect();
          if (tr.width > 0 && tr.height > 0) {
            targetForClick = textChild;
            targetRect = tr;
          }
        } else {
          try {
            const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, null, false);
            let node;
            while ((node = walker.nextNode())) {
              if (node.textContent && node.textContent.trim().length > 0) {
                const range = document.createRange();
                range.selectNodeContents(node);
                const rr = range.getBoundingClientRect();
                if (rr.width > 0 && rr.height > 0) {
                  targetRect = rr;
                  break;
                }
              }
            }
          } catch (_) {}
        }
      }

      const rawX = resolvedByCoordsOnly
        ? action.x
        : hasCoords
          ? targetRect.left + action.x
          : targetRect.left + targetRect.width / 2;
      const rawY = resolvedByCoordsOnly
        ? action.y
        : hasCoords
          ? targetRect.top + action.y
          : targetRect.top + targetRect.height / 2;
      const x = Math.max(4, Math.min(window.innerWidth - 8, rawX));
      const y = Math.max(4, Math.min(window.innerHeight - 8, rawY));
      const label = getElementLabel(targetForClick) || getElementLabel(el) || action.ref || action.text || action.selector || `${Math.round(x)},${Math.round(y)}`;

      await moveCursorTo(x, y, `🖱️ Clic · ${label}`);

      if (!fast && inner) {
        inner.style.transition = 'transform 0.07s cubic-bezier(0.4, 0, 0.2, 1)';
        inner.style.transform = 'scale(0.82) translate(1px, 2px) rotate(-4deg)';
        await wait(70);
      }

      try { el.classList.add('ob-element-highlight'); } catch {}
      triggerRipple(x, y);

      const anchor = el.tagName === 'A' ? el : el.closest('a');
      if (anchor && anchor.target && anchor.target.toLowerCase() === '_blank') {
        anchor.target = '_self';
      }

      try {
        el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, view: window, clientX: x, clientY: y }));
        el.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, cancelable: true, view: window, clientX: x, clientY: y }));
        if (!hasCoords && el.tagName !== 'CANVAS' && typeof el.click === 'function') {
          el.click();
        } else {
          el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window, clientX: x, clientY: y }));
        }
      } catch (_) {}

      if (!fast && inner) {
        inner.style.transition = 'transform 0.16s cubic-bezier(0.175, 0.885, 0.32, 1.35)';
        inner.style.transform = 'scale(1.08) rotate(0deg)';
        await wait(140);
        inner.style.transition = 'transform 0.08s ease-out';
        inner.style.transform = 'scale(1) rotate(0deg)';
        await wait(50);
        inner.style.transition = '';
      } else if (!document.hidden) {
        await wait(85);
      }

      try { el.classList.remove('ob-element-highlight'); } catch {}
      hideBadge();
      scheduleFadeout();

      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    if (action.type === 'fill') {
      const el = window.__openBrowserAgentRefs?.get(action.ref);
      if (!el?.isConnected) throw new Error('Elemento no encontrado o desconectado; toma un snapshot nuevo.');

      const valStr = String(action.value ?? action.text ?? '');
      const rect = el.getBoundingClientRect();
      const isOffscreen = rect.top < 0 || rect.bottom > window.innerHeight || rect.left < 0 || rect.right > window.innerWidth;
      if (isOffscreen) {
        el.scrollIntoView({ behavior: fast ? 'auto' : 'smooth', block: 'center', inline: 'nearest' });
        if (!fast) await waitForScrollSettle(el);
      }

      const freshRect = el.getBoundingClientRect();
      const x = Math.max(4, Math.min(window.innerWidth - 8, freshRect.left + 12));
      const y = Math.max(4, Math.min(window.innerHeight - 8, freshRect.top + freshRect.height / 2));
      const preview = valStr.length > 16 ? valStr.slice(0, 14) + '…' : valStr;

      await moveCursorTo(x, y, `⌨️ Escribir · "${preview}"`);

      try { el.classList.add('ob-element-highlight'); } catch {}
      el.focus();

      // Type visibly into the element
      if (valStr.length > 0 && !fast && valStr.length <= 40) {
        let currentVal = '';
        for (let i = 0; i < valStr.length; i++) {
          currentVal += valStr[i];
          if (el.isContentEditable) {
            el.textContent = currentVal;
          } else if ('value' in el) {
            const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')?.set;
            if (setter) setter.call(el, currentVal);
            else el.value = currentVal;
          }
          el.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: valStr[i] }));
          await wait(Math.min(28, Math.max(12, 280 / valStr.length)));
        }
      } else {
        if (el.isContentEditable) {
          el.textContent = valStr;
        } else if ('value' in el) {
          const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value')?.set;
          if (setter) setter.call(el, valStr);
          else el.value = valStr;
        } else {
          throw new Error('El elemento no es editable.');
        }
        el.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: valStr }));
      }

      el.dispatchEvent(new Event('change', { bubbles: true }));

      if (!fast) await wait(120);
      try { el.classList.remove('ob-element-highlight'); } catch {}
      hideBadge();
      scheduleFadeout();

      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    if (action.type === 'press') {
      const el = (action.ref ? window.__openBrowserAgentRefs?.get(action.ref) : null) || document.activeElement || document.body || document.documentElement;
      if (!el) throw new Error('No hay elemento activo para presionar la tecla.');

      if (!fast) {
        const rect = el.getBoundingClientRect ? el.getBoundingClientRect() : { width: 0, height: 0 };
        if (rect.width > 0 && rect.height > 0) {
          const x = Math.max(4, Math.min(window.innerWidth - 8, rect.left + rect.width / 2));
          const y = Math.max(4, Math.min(window.innerHeight - 8, rect.top + rect.height / 2));
          await moveCursorTo(x, y, `⤶ Tecla [${action.key || 'Enter'}]`);
        }
      }

      const key = action.key === 'Space' ? ' ' : (action.key || 'Enter');
      const init = {
        key,
        code: key === 'Enter' ? 'Enter' : (action.key || key),
        keyCode: key === 'Enter' ? 13 : (key === 'Tab' ? 9 : 0),
        which: key === 'Enter' ? 13 : (key === 'Tab' ? 9 : 0),
        bubbles: true,
        cancelable: true
      };
      el.dispatchEvent(new KeyboardEvent('keydown', init));
      el.dispatchEvent(new KeyboardEvent('keypress', init));

      if (key === 'Tab') {
        const focusable = Array.from(document.querySelectorAll(
          'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
        )).filter((node) => {
          const r = node.getBoundingClientRect();
          const s = getComputedStyle(node);
          return r.width > 0 && r.height > 0 && s.display !== 'none' && s.visibility !== 'hidden';
        });
        if (focusable.length > 0) {
          const idx = focusable.indexOf(document.activeElement);
          const next = focusable[(idx + 1) % focusable.length];
          try { next.focus(); } catch (_) {}
        }
      } else if (key === 'Enter' || action.key === 'Enter' || action.key === 'Space') {
        const tag = (el.tagName || '').toLowerCase();
        const role = (el.getAttribute && el.getAttribute('role')) || '';
        if (tag === 'button' || tag === 'a' || tag === 'summary' || role === 'button' || role === 'link' || (tag === 'input' && ['button', 'submit', 'checkbox', 'radio'].includes((el.type || '').toLowerCase()))) {
          try { el.click(); } catch (_) {}
        } else {
          const form = el.form || (el.closest && el.closest('form'));
          if ((key === 'Enter' || action.key === 'Enter') && form && !(el instanceof HTMLTextAreaElement)) {
            try { form.requestSubmit(); } catch { try { form.submit(); } catch (_) {} }
          }
        }
      }

      el.dispatchEvent(new KeyboardEvent('keyup', init));

      if (!fast) await wait(100);
      hideBadge();
      scheduleFadeout();

      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    if (action.type === 'proceed_unsafe') {
      try {
        if (window.certificateErrorPageController && typeof window.certificateErrorPageController.proceed === 'function') {
          window.certificateErrorPageController.proceed();
          window.__open_browser_action_status = { done: true, ok: true };
          return;
        }
      } catch (_) {}

      const detailsBtn = document.querySelector('#details-button, #advancedButton, button[id*="details"], button[id*="advanced"]');
      if (detailsBtn) {
        try { detailsBtn.click(); } catch (_) {}
        await wait(80);
      }

      const proceedEl = document.querySelector('#proceed-link, #exceptionDialogButton, a[id*="proceed"], button[id*="proceed"]') ||
        Array.from(document.querySelectorAll('a, button')).find((node) => {
          const txt = (node.innerText || node.textContent || '').toLowerCase();
          return txt.includes('proceed') || txt.includes('continuar') || txt.includes('avanzar') || txt.includes('unsafe') || txt.includes('no seguro');
        });

      if (!proceedEl) {
        throw new Error('No se encontró la opción para continuar en la página de advertencia de certificado.');
      }
      try { proceedEl.click(); } catch (_) {}
      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    if (action.type === 'hover') {
      const el = window.__openBrowserAgentRefs?.get(action.ref);
      if (!el?.isConnected) throw new Error('Elemento no encontrado para hover.');

      const rect = el.getBoundingClientRect();
      const isOffscreen = rect.top < 0 || rect.bottom > window.innerHeight || rect.left < 0 || rect.right > window.innerWidth;
      if (isOffscreen) {
        el.scrollIntoView({ behavior: fast ? 'auto' : 'smooth', block: 'center', inline: 'nearest' });
        if (!fast) await waitForScrollSettle(el);
      }

      const freshRect = el.getBoundingClientRect();
      const x = Math.max(4, Math.min(window.innerWidth - 8, freshRect.left + freshRect.width / 2));
      const y = Math.max(4, Math.min(window.innerHeight - 8, freshRect.top + freshRect.height / 2));
      const label = getElementLabel(el) || action.ref;

      await moveCursorTo(x, y, `👁️ Inspeccionar · ${label}`);
      try { el.classList.add('ob-element-highlight'); } catch {}

      el.dispatchEvent(new MouseEvent('mouseover', { bubbles: true }));
      el.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));

      if (!fast) await wait(200);
      try { el.classList.remove('ob-element-highlight'); } catch {}
      hideBadge();
      scheduleFadeout();

      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    if (action.type === 'scroll') {
      const dx = Number(action.deltaX || 0);
      const dy = Number(action.deltaY || 0);

      if (!fast) {
        const dir = dy > 0 ? '↓' : (dy < 0 ? '↑' : (dx > 0 ? '→' : '←'));
        const cx = window.innerWidth / 2;
        const cy = window.innerHeight / 2;
        await moveCursorTo(cx, cy, `↕️ Desplazar [${dir}]`);
      }

      window.scrollBy({ top: dy, left: dx, behavior: fast ? 'auto' : 'smooth' });

      if (!fast) await waitForScrollSettle(null);
      hideBadge();
      scheduleFadeout();

      window.__open_browser_action_status = { done: true, ok: true };
      return;
    }

    window.__open_browser_action_status = { done: true, ok: false, error: 'Acción no soportada en overlay' };
  } catch (err) {
    window.__open_browser_action_status = { done: true, ok: false, error: String(err?.message || err) };
  }
})();
