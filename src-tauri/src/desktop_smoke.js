// 仅注入测试进程的隐藏窗口，走打包后的 Svelte 界面与真实 IPC。
(async function () {
  const { invoke, metadata } = window.__TAURI_INTERNALS__;
  const label = metadata.currentWindow.label;
  const find = (selector) => document.querySelector(selector);
  const button = (text) =>
    Array.from(document.querySelectorAll('button')).find((b) => b.textContent.trim() === text);
  const requireState = (ok, name) => {
    if (!ok) throw Error(name);
  };
  // Windows 会节流隐藏窗口的动画时钟。允许完整播放两次坐下、起身和两次探头。
  const deadline = Date.now() + (label === 'pet' ? 105000 : 35000);
  async function waitFor(name, test, expectedConflict = false) {
    while (Date.now() < deadline) {
      const error = find('[role=alert]');
      if (error && !expectedConflict) throw Error(error.textContent);
      if (await test()) return;
      await new Promise((resolve) => setTimeout(resolve, 80));
    }
    throw Error(name + ' 超时 ' + document.body.textContent.trim().slice(0, 160));
  }
  function input(selector, text) {
    const control = find(selector);
    control.value = text;
    control.dispatchEvent(new Event('input', { bubbles: true }));
  }
  const focus = () => window.dispatchEvent(new Event('focus'));
  const denied = async (command, payload = {}, reason = '无权') => {
    try {
      await invoke(command, payload);
    } catch (e) {
      requireState(String(e).includes(reason), command + ' 的拒绝原因不符 ' + String(e));
      return;
    }
    throw Error(command + ' 意外获准');
  };
  const actionButton = (text) =>
    Array.from(document.querySelectorAll('.local-actions button')).find(
      (b) => b.textContent.trim() === text,
    );
  const stepBook = (step) => invoke('smoke_book_stage', { step });
  const waitBook = (step) => waitFor('魔法书同步 ' + step, async () => (await stepBook()) >= step);
  const positionBook = (movePanel = false) => invoke('smoke_book_position', { movePanel });
  async function checkVoicePolicy() {
    button('语音').click();
    await waitFor('语音设置', () => find('.voice-modes input[value=gpt_sovits]'));
    find('.voice-modes input[value=gpt_sovits]').click();
    await waitFor('语音资源管理', () => find('.resource-options .idle-time input'));
    const [guard, fullscreen] = document.querySelectorAll('.resource-options input[type=checkbox]');
    requireState(guard.checked && !fullscreen.checked, '显存和全屏保护默认值不正确');
    fullscreen.click();
    input('.resource-options .idle-time input', '15');
    // 仅保存策略，不在隐藏窗口测试中启动真实模型。
    find('.voice-modes input[value=disabled]').click();
    await waitFor('关闭朗读', () => !find('.resource-options'));
    button('保存设置').click();
    await waitFor('保存资源策略', async () => {
      const saved = await invoke('get_settings');
      return saved.voice_output_mode === 'disabled' && saved.voice_vram_guard &&
        saved.voice_pause_fullscreen && saved.voice_idle_minutes === 15 &&
        !find('fieldset').disabled;
    });
    const runtime = await invoke('get_voice_runtime', { checkOutput: false });
    requireState(runtime.output === null, '只查麦克风时不应返回显卡信息');
  }
  async function checkLocalActions() {
    const fixture = await invoke('smoke_action_fixture');
    button('本地插件').click();
    await waitFor('空登记表', () => actionButton('添加动作'));
    const initial = await invoke('get_local_actions');
    requireState(initial.actions.length === 0 && !initial.enabled, '插件默认设置异常');
    actionButton('添加动作').click();
    await waitFor('添加动作表单', () => find('#action-program'));
    input('.action-editor .pair input', '临时验收');
    find('.icon-choice [aria-label="游戏手柄"]').click();
    await waitFor('选择预设图标', () =>
      find('.icon-choice [aria-label="游戏手柄"][aria-pressed="true"]'),
    );
    // 用画布生成一次性图片，验证文件选择后的缩放、独立保存和展示，不访问机器上的私人图片。
    const sample = document.createElement('canvas');
    sample.width = 120;
    sample.height = 80;
    const context = sample.getContext('2d');
    context.fillStyle = '#175792';
    context.fillRect(12, 8, 96, 64);
    const files = new DataTransfer();
    files.items.add(
      new File([await new Promise((done) => sample.toBlob(done))], '临时图标.png', {
        type: 'image/png',
      }),
    );
    const upload = find('.icon-choice input[type=file]');
    upload.files = files.files;
    upload.dispatchEvent(new Event('change', { bubbles: true }));
    await waitFor('上传缩略图', () => find('.icon-choice img')?.naturalWidth === 64);
    input('#action-program', fixture.program);
    input('#action-cwd', fixture.cwd);
    for (const [index, arg] of fixture.args.entries()) {
      actionButton('添加参数').click();
      const selector = '.arg textarea[aria-label="参数 ' + (index + 1) + '"]';
      await waitFor('填入参数', () => find(selector));
      input(selector, arg);
    }
    actionButton('保存动作').click();
    await waitFor(
      '保存未启用动作',
      () => actionButton('核对并启用') && !actionButton('核对并启用').disabled,
    );
    const {
      actions: [action],
    } = await invoke('get_local_actions');
    requireState(
      !action.enabled &&
        action.timeoutSec === 180 &&
        action.args.length === 5 &&
        action.icon.startsWith('data:image/png;base64,') &&
        !JSON.stringify(action).includes('临时图标.png'),
      '保存绕过了信任流程',
    );
    await denied('run_local_action', { id: action.id }, '总开关');
    find('.local-actions .master').click();
    await waitFor(
      '打开总开关',
      () => find('.master')?.getAttribute('aria-pressed') === 'true' && !find('.master').disabled,
    );
    await denied('run_local_action', { id: action.id }, '信任');
    await denied('run_local_action', { id: 'forged' }, '找不到');
    actionButton('核对并启用').click();
    await waitFor(
      '完整参数',
      () => document.querySelectorAll('.configuration li').length === fixture.args.length,
    );
    requireState(find('.configuration').textContent.includes(fixture.cwd), '未展示工作目录');
    actionButton('确认信任并启用').click();
    await waitFor('菜单运行完成', () =>
      find('.recent')?.textContent.includes('<b>临时结果标记</b>'),
    );
    requireState(!find('.recent b'), '错误解析为网页');
    const done = (await invoke('get_local_actions')).actions[0].lastRun;
    requireState(done.status === 'success' && done.exitCode === 0, '未收到成功结果');
    const prior = await invoke('list_main_session_history', { limit: 10 });
    requireState(
      prior.length === 2 && !JSON.stringify(prior).includes('临时结果标记'),
      '插件输出进入了会话',
    );
    await waitBook(4);
    const fromBook = (await invoke('get_local_actions')).actions[0].lastRun;
    requireState(
      fromBook.status === 'running' && fromBook.runId !== done.runId,
      '合上书时脚本意外停止',
    );
    await waitFor(
      '取消魔法书启动的动作',
      () => actionButton('取消运行') && !actionButton('取消运行').disabled,
    );
    actionButton('取消运行').click();
    await waitFor(
      '魔法书动作已停止',
      () =>
        find('.recent')?.textContent.includes('已取消') &&
        actionButton('试运行') &&
        !actionButton('试运行').disabled,
    );
    actionButton('试运行').click();
    await waitFor(
      '试运行可取消',
      () => actionButton('取消运行') && !actionButton('取消运行').disabled,
    );
    await denied('cancel_local_action', { id: action.id, runId: done.runId }, '已经结束');
    actionButton('取消运行').click();
    await waitFor(
      '试运行取消',
      () => find('.recent')?.textContent.includes('已取消') && !find('.master').disabled,
    );
    find('.local-action [aria-label="移除"]').click();
    await waitFor('移除确认', () => actionButton('确认移除'));
    actionButton('确认移除').click();
    await waitFor('移除登记', () => find('.local-actions .empty'));
  }
  const reply = '一起庆祝吧。';
  async function checkWindow() {
    await waitFor('加载视图', () => find('main'));
    requireState(!(await invoke('plugin:window|is_visible', { label })), '测试窗口意外显示');
    const settings = await invoke('get_settings');
    requireState(settings.search_api_configured && !settings.search_api_key, '搜索密钥显示异常');
    if (label !== 'settings') {
      await denied('get_local_actions');
      await denied('update_local_actions', {
        revision: 0,
        change: { type: 'master', enabled: true },
        label: 'settings',
      });
      await denied('choose_local_action_path', { kind: 'directory' });
      await denied('cancel_local_action', { id: 'id', runId: 'test' });
    }
    if (!['pet-menu', 'action-book'].includes(label)) await denied('list_quick_actions');
    if (!['pet', 'action-book'].includes(label)) {
      await denied('get_action_book');
      await denied('set_action_book_open', { open: true });
    }
    if (label !== 'action-book') {
      await denied('reset_action_book');
      await denied('drag_action_book');
    }
    if (label !== 'pet') await denied('take_local_action_notices');
    if (!['settings', 'pet-menu', 'action-book'].includes(label))
      await denied('run_local_action', { id: 'id', label: 'settings' });
    switch (label) {
      case 'pet':
        await waitFor(
          '初始化心情和立绘',
          () => find('.pet')?.title === '平静' && find('.pet img').naturalWidth,
        );
        requireState(!find('.magic-book'), '空登记意外显示魔法书');
        find('.pet').click();
        await waitFor('对话框', () => find('form input'));
        input('form input', '今天好开心');
        await waitFor('发送按钮', () => find('form button:not(:disabled)'));
        find('form').requestSubmit();
        await waitFor(
          '模型回复和心情事件',
          () =>
            find('.speech-body')?.textContent.trim() === reply && find('.pet')?.title === '愉快',
        );
        const records = await invoke('list_main_session_history', { limit: 10 });
        requireState(
          records.some(
            (message) =>
              message.content === reply && message.japanese_text === '一緒にお祝いしましょう。',
          ),
          '气泡和语音稿没有分开',
        );
        requireState((await invoke('get_mood')).label === '愉快', '心情状态未保存');
        find('.bubble-close')?.click();
        await waitFor('进度通知', () => find('.speech-body')?.textContent.includes('临时进度标记'));
        await invoke('smoke_saw_progress');
        await waitFor('结果气泡', () =>
          find('.speech-body')?.textContent.includes('临时验收 · <b>临时结果标记</b>'),
        );
        requireState(
          !find('.speech-body b') && !find('.speech-body').textContent.includes('临时进度标记'),
          '插件文字被解释或前一次进度未替换',
        );
        find('.bubble-close')?.click();
        await waitFor('魔法书出现', () => find('.magic-book[aria-expanded="false"]'));
        const flip = (open) =>
          waitFor(
            '书页变化',
            async () =>
              (await invoke('get_action_book')).open === open &&
              find('.magic-book')?.getAttribute('aria-expanded') === String(open),
          );
        find('.magic-book').click();
        await flip(true);
        await stepBook(1);
        await waitBook(2);
        find('.magic-book').click();
        await flip(false);
        find('.magic-book').click();
        await flip(true);
        await new Promise((resolve) => setTimeout(resolve, 330));
        await flip(true);
        await stepBook(3);
        await waitBook(4);
        await waitFor('面板关闭同步书封', () => !find('.magic-book.opened'));
        await waitFor('移除登记后隐藏魔法书', () => !find('.magic-book'));
        {
          // 只缩短这一测试窗口的姿势等待，过渡、图集、原生位置和像素 IPC 走实际实现。
          const timer = window.setTimeout;
          let alarm, returnAlarm, spellAlarm;
          window.setTimeout = (fn, ms, ...args) => {
            const id = timer(fn, ms, ...args);
            if (ms >= 900000) alarm = { id, fn };
            if (ms >= 360000 && ms <= 720000) spellAlarm = { id, fn };
            if (ms >= 20000 && ms <= 40000) returnAlarm = { id, fn };
            return id;
          };
          const trigger = (draw) => {
            requireState(alarm, '没有安排下次姿势切换');
            const next = alarm;
            alarm = null;
            clearTimeout(next.id);
            const random = Math.random;
            try {
              Math.random = () => draw;
              void next.fn();
            } finally {
              Math.random = random;
            }
          };
          const drop = (atTaskbar) => invoke('smoke_pet_motion', { atTaskbar });
          const canvas = find('.pet canvas');
          const ctx = canvas.getContext('2d');
          const pose = (name) => canvas.dataset.pose === name;
          const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
          const checkHits = async (name, points, expected) => {
            const rect = canvas.getBoundingClientRect();
            const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height);
            const visible = points.map(([x, y]) => pixels.data[(y * canvas.width + x) * 4 + 3] > 16);
            requireState(visible.join() === expected, name + '可见像素异常 ' + visible);
            const physical = points.map(([x, y]) => [
              (rect.left + (x + 0.5) * rect.width / canvas.width) * devicePixelRatio,
              (rect.top + (y + 0.5) * rect.height / canvas.height) * devicePixelRatio,
            ]);
            await waitFor(name + '命中与画布一致', async () =>
              (await invoke('smoke_pet_motion', { points: physical })).join() === expected);
          };
          const selectHead = async (head, currentPose) => {
            requireState((await invoke('set_pet_head', { head })) === head, '头型命令回传错误');
            await waitFor('同步头型 ' + head, () => canvas.dataset.head === head);
            requireState(pose(currentPose),
              '切换到 ' + head + ' 时预期姿势 ' + currentPose + '，实际 ' + (canvas.dataset.pose || '站立'));
            requireState((await invoke('get_settings')).pet_head === head, '头型没有保存');
          };
          await drop(true);
          await waitFor('任务栏坐下', () => pose('seated') && alarm);
          await checkHits('坐姿', [[360, 170], [224, 383], [230, 540], [37, 81]], 'false,true,true,false');
          const scheduled = alarm;
          await selectHead('bare', 'seated');
          const bare = ctx.getImageData(0, 0, canvas.width, canvas.height);
          await selectHead('cat', 'seated');
          const cat = ctx.getImageData(0, 0, canvas.width, canvas.height);
          const ears = [];
          // 各取一个离轮廓足够远的耳内点。摆动过程中仍须可点，切回无帽后都须穿透。
          for (const [left, right] of [[85, 200], [222, 335]]) {
            let picked;
            for (let y = 200; y < 300 && !picked; y++) {
              for (let x = left; x < right; x++) {
                const inside = [-7, 0, 7].every((dy) => [-7, 0, 7].every((dx) => {
                  const i = 4 * ((y + dy) * canvas.width + x + dx) + 3;
                  return cat.data[i] > 230 && bare.data[i] < 10;
                }));
                if (inside) { picked = [x, y]; break; }
              }
            }
            requireState(picked, '没有找到独立的猫耳像素');
            ears.push(picked);
          }
          await checkHits('双耳', ears, 'true,true');
          await selectHead('bare', 'seated');
          await checkHits('无帽', ears, 'false,false');
          requireState(scheduled === alarm, '换头重置了等待计时');
          await selectHead('cat', 'seated');
          trigger(0.999);
          if (!reduced) await waitFor('自然起身开始', () => pose('stand'));
          await waitFor('起身完成', () => !canvas.dataset.pose);
          const taskbar = (align) => invoke('smoke_taskbar', { align });
          const monitor = await invoke('smoke_taskbar', { align: false, restore: true });
          if (monitor) {
            // 模拟读取上屏旧锚点。先独立验证一次定位结果，再测试脚底吸附。
            await new Promise(resolve => timer(resolve, 350));
            const restored = await taskbar(false);
            requireState(Math.abs(restored.center - monitor.center) <= 1 &&
              Math.abs(restored.windowBottom - monitor.windowBottom) <= 1, '跨屏恢复位置发生偏移');
            await taskbar(true);
            await waitFor('上屏任务栏吸附', () => invoke('pet_at_taskbar'));
            const before = await taskbar(false);
            await drop(true);
            await waitFor('第二次坐稳', () => pose('seated') && alarm);
            // 设置窗口也会让后台任务投递回复。先等真实回复全部送到，避免与单击场景共用口型计时。
            await waitFor('后台回复已入库', async () =>
              (await invoke('list_agent_runs')).some((job) =>
                job.kind === 'general' && job.summary === '周末读书计划已经整理好。'));
            await waitFor('收起正在显示的回复', () => {
              const close = find('.bubble-close');
              if (close) close.click();
              return !close;
            });
            const get = ctx.getImageData.bind(ctx);
            let clear = 0, leak = false, samples = 0;
            ctx.getImageData = (...args) => {
              const frame = get(...args);
              if (pose('sink')) {
                samples++;
                let last = frame.data.length - 1;
                while (last >= 0 && frame.data[last] === 0) last -= 4;
                if (last < 0) clear++;
                if (last >= 4 * frame.width * 572) leak = true;
              }
              return frame;
            };
            trigger(0);
            await waitFor('从坐姿下沉后探头', () => pose('peeking'));
            if (!reduced) requireState(samples > 1 && clear > 0 && !leak, '下沉越界或缺少遮挡帧');
            requireState(getComputedStyle(find('.pet')).filter === 'none', '探头仍有越界投影');
            await checkHits('探头', [[152, 575], [208, 575], [200, 537], [208, 208]], 'true,false,true,false');
            await selectHead('hat', 'peeking');
            await selectHead('cat', 'peeking');
            returnAlarm = null;
            await invoke('smoke_pet_motion', { tapped: true });
            await waitFor('单击后安静探头', () => pose('watching') && returnAlarm);
            const firstHold = returnAlarm;
            await invoke('smoke_pet_motion', { tapped: true });
            await waitFor('再次单击刷新探头时间', () => pose('watching') && returnAlarm !== firstHold);
            await invoke('smoke_pet_motion', { playing: true });
            await waitFor('朗读时抬头', () => pose('talking'));
            await checkHits('抬头', [[152, 575], [202, 575], [200, 537], [208, 208]], 'false,true,true,false');
            await selectHead('bare', 'talking');
            await selectHead('cat', 'talking');
            find('.pet').click();
            await waitFor('探头时打开输入框', () => find('.pet-composer input'));
            const edit = find('.pet-composer input');
            const inputRect = edit.getBoundingClientRect();
            const drawRect = canvas.getBoundingClientRect();
            const cx = inputRect.left + inputRect.width / 2;
            const cy = inputRect.top + inputRect.height / 2;
            requireState(
              find('.pet-composer').getBoundingClientRect().bottom < drawRect.top + drawRect.height * 367 / 581 &&
                document.elementFromPoint(cx, cy) === edit,
              '探头时帽子和输入框互相遮挡',
            );
            const points = [[cx * devicePixelRatio, cy * devicePixelRatio]];
            await waitFor('原生输入框可点击', async () => (await invoke('smoke_pet_motion', { points }))[0]);
            find('.pet-composer [aria-label="关闭输入"]').click();
            await waitFor('关闭后透明区域恢复穿透', async () => !(await invoke('smoke_pet_motion', { points }))[0]);
            returnAlarm = null;
            await invoke('smoke_pet_motion', { playing: false });
            await waitFor('朗读结束后闭嘴停留', () => pose('watching') && returnAlarm);
            clearTimeout(returnAlarm.id);
            returnAlarm.fn();
            await waitFor('探头计时到期后缩回', () => pose('peeking'));
            ctx.getImageData = get;
            const after = await taskbar(false);
            requireState(before.x === after.x && before.windowBottom === after.windowBottom &&
              after.anchor === after.edge && after.windowBottom <= after.screenBottom, '躲藏跨屏或移动了窗口');
            await invoke('smoke_pet_motion', { dragging: true });
            await waitFor('拖动立刻退出躲藏', () => !canvas.dataset.pose);
            await drop(true);
            await new Promise(resolve => timer(resolve, 350));
            requireState(!canvas.dataset.pose, '沿任务栏拖动后不应重播坐下');
          }
          await drop(true);
          if (!reduced) await waitFor('坐下过渡开始', () => pose('sit'));
          else await waitFor('减少动态效果的静止坐姿', () => pose('seated'));
          await invoke('smoke_pet_motion', { dragging: true });
          await waitFor('拖动中断动画', () => !canvas.dataset.pose);
          await drop(false);
          if (!reduced) {
            // 只在隔离窗口模拟页面可见及 150% 立绘，不写用户设置，不改变系统缩放或真实窗口可见性。
            const hidden = Object.getOwnPropertyDescriptor(document, 'hidden');
            const read = Storage.prototype.getItem;
            const setVisible = (visible) => {
              Object.defineProperty(document, 'hidden', { configurable: true, value: !visible });
              document.dispatchEvent(new Event('visibilitychange'));
            };
            const cast = async () => {
              await waitFor('安排施法等待', () => spellAlarm && alarm);
              const next = spellAlarm;
              spellAlarm = null;
              clearTimeout(next.id);
              void next.fn();
              await waitFor('加载施法画布', () => pose('spell'));
            };
            try {
              setVisible(false);
              spellAlarm = null;
              Storage.prototype.getItem = function(key) {
                return key === 'petImageSize' ? '150' : read.call(this, key);
              };
              window.dispatchEvent(new Event('storage'));
              await waitFor('最大立绘', () => find('.pet img').clientHeight === 297);
              setVisible(true);
              await waitFor('站姿待机已恢复', () => !canvas.hidden && !canvas.dataset.pose);
              await new Promise(resolve => timer(resolve, 250));
              const beforeCast = await taskbar(false);
              const seatedAlarm = alarm;
              await cast();
              await waitFor('施法时窗口容纳完整杖尖', () => {
                const box = canvas.getBoundingClientRect();
                return box.width >= 479 && box.left >= -1 && box.right <= window.innerWidth + 1;
              });
              await selectHead('bare', 'spell');
              await selectHead('cat', 'spell');
              await selectHead('hat', 'spell');
              await waitFor('七股乌云在头顶汇聚', () =>
                pose('spell') && ctx.getImageData(270, 58, 1, 1).data[3] > 200);
              await checkHits('施法', [[12, 14], [270, 58], [316, 342]], 'false,true,true');
              await waitFor('乌云随挥杖向右离场', () =>
                pose('spell') && ctx.getImageData(540, 58, 1, 1).data[3] > 200);
              await waitFor('施法结束恢复呼吸', () => !canvas.dataset.pose && spellAlarm);
              requireState(seatedAlarm === alarm, '施法重置了坐下时刻');
              const afterCast = await taskbar(false);
              if (beforeCast && afterCast)
                requireState(beforeCast.center === afterCast.center &&
                  beforeCast.windowBottom === afterCast.windowBottom &&
                  Math.abs(beforeCast.anchor - afterCast.anchor) <= 1, '放大施法画布导致脚底漂移');
              await cast();
              await invoke('smoke_pet_motion', { playing: true });
              await waitFor('朗读打断施法', () => !canvas.dataset.pose);
              await invoke('smoke_pet_motion', { playing: false });
            } finally {
              Storage.prototype.getItem = read;
              window.dispatchEvent(new Event('storage'));
              if (hidden) Object.defineProperty(document, 'hidden', hidden);
              else delete document.hidden;
              document.dispatchEvent(new Event('visibilitychange'));
            }
          }
          window.setTimeout = timer;
        }
        break;
      case 'action-book': {
        await denied('run_local_action', { id: 'id' }, '打开魔法书');
        await denied('set_action_book_open', { open: true }, '桌宠旁');
        await waitBook(1);
        await waitFor(
          '面板打开',
          () =>
            find('.palette.open .spell img')?.naturalWidth === 64 &&
            !find('.palette.open .spell').disabled,
        );
        const [item] = await invoke('list_quick_actions');
        requireState(
          Object.keys(item).sort().join(',') === 'icon,id,name,running',
          '面板有额外字段',
        );
        const initial = await positionBook();
        const moved = await positionBook(true);
        requireState(moved[0] !== initial[0], '面板无法移动');
        await waitFor('原生拖动', async () => (await positionBook())[0] === moved[0]);
        await new Promise((resolve) => setTimeout(resolve, 300));
        await stepBook(2);
        await waitBook(3);
        requireState((await positionBook())[0] === moved[0], '再次打开时未保留拖动位置');
        find('[aria-label="回到桌宠上方"]').click();
        await waitFor('恢复默认定位', async () => (await positionBook())[0] === initial[0]);
        find('.spell').click();
        await waitFor(
          '从魔法书一键启动',
          () => find('.spell')?.disabled && find('.drag [role="status"]'),
        );
        await denied('run_local_action', { id: item.id }, '正在运行');
        find('[aria-label="合上魔法书"]').click();
        await waitFor('面板退出', () => !find('.palette.open') && find('.book-window').inert);
        await denied('run_local_action', { id: item.id }, '打开魔法书');
        await stepBook(4);
        break;
      }
      case 'settings': {
        focus();
        await waitFor('读取设置', () => find('fieldset'));
        button('记忆').click();
        await waitFor(
          '五份记忆文档',
          () => document.querySelectorAll('.chapters button').length === 5,
        );
        const body = '我在晴天喜欢散步';
        input('.documents textarea', body);
        await waitFor('文档保存按钮', () => !button('保存此文档')?.disabled);
        button('保存此文档').click();
        await waitFor('保存文档', () => find('.documents [role=status]'));
        const docs = await invoke('list_memories');
        requireState(docs.find((doc) => doc.id === 'profile')?.body === body, '重新读取文档不一致');
        await waitFor(
          '主会话完成',
          async () => (await invoke('list_main_session_history', { limit: 10 })).length === 2,
        );
        await checkVoicePolicy();
        await checkLocalActions();
        button('日语学习').click();
        await waitFor('内置词本', () => find('.study')?.textContent.includes('日常日语'));
        find('.study .study-switch button').click();
        await waitFor(
          '启用学习模式',
          () => find('.study-switch button').getAttribute('aria-pressed') === 'true',
        );
        button('保存设置').click();
        await waitFor('启用本地出题', () => button('现在练一题') && !button('现在练一题').disabled);
        const accepted = await invoke('send_text_message', {
          content: '每天学3个新词，重点练读音',
        });
        requireState(
          accepted.session === 'study' && accepted.content.includes('读音'),
          '学习偏好没有生效',
        );
        const lesson = await invoke('send_text_message', { content: '考考我' });
        requireState(lesson.quiz.options.length === 3, '本地复习出题失败');
        const answer = await invoke('answer_quiz', {
          quizId: lesson.quiz.quiz_id,
          selectedIndex: 0,
        });
        requireState(answer.status === 'ok', '作答失败');
        const home = await invoke('get_learning_home');
        requireState(home.profile.daily_new === 3 && home.plan.attempts === 1, '进度未更新');
        await waitFor('收到答题反馈', async () =>
          (await invoke('list_study_history')).messages.some(
            (item) => item.trigger_type === 'study_feedback',
          ),
        );
        input('.task-input textarea', '新增日语单词「傘」，附例句');
        button('后台整理').click();
        await waitFor(
          '学习后台任务完成',
          async () => (await invoke('list_agent_runs'))[0]?.status === 'done',
        );
        const current = await invoke('get_learning_home');
        requireState(current.groups[0].word_count === 41, '没有保存新增词条');
        button('词本').click();
        await waitFor('打开词本', () => find('.filters input'));
        input('.filters input', 'かさ');
        await waitFor('查找新词', () => find('[aria-label="移除 傘"]'));
        const groupId = current.groups[0].id;
        const addedWord = async () =>
          (await invoke('list_group_words', { groupId })).find((w) => w.word === '傘');
        const original = await addedWord();
        find('[aria-label="编辑 傘"]').click();
        const meaningInput = '.edit-area input[maxlength="160"]';
        await waitFor('准备编辑', () => find(meaningInput));
        input(meaningInput, '雨伞、伞');
        // 模拟后台或另一个窗口在有草稿时更新双语例句。
        await invoke('apply_study_change', {
          groupId,
          revision: original.revision,
          edit: {
            action: 'edit',
            id: original.id,
            example: '傘を貸してください。',
            example_zh: '请借我一把伞。',
          },
        });
        await waitFor('收到记录冲突', () => button('保留草稿继续修改'), true);
        button('保留草稿继续修改').click();
        await waitFor(
          '合并变更',
          () => !find('.edit-area [role=alert]') && !button('保存词条').disabled,
          true,
        );
        requireState(find(meaningInput).value === '雨伞、伞', '编辑草稿丢失');
        button('保存词条').click();
        await waitFor('保存合并结果', () => !find('.edit-area'));
        const merged = await addedWord();
        requireState(
          merged.meaning === '雨伞、伞' &&
            merged.example === '傘を貸してください。' &&
            merged.example_zh === '请借我一把伞。',
          '词条合并结果错误',
        );
        input('.filters input', 'かさ');
        await waitFor('查找已改词条', () => find('[aria-label="移除 傘"]'));
        find('[aria-label="移除 傘"]').click();
        await waitFor(
          '词条归档',
          async () => (await invoke('get_learning_home')).archived.length === 1,
        );
        button('整理记录').click();
        await waitFor('查看回收站', () => button('回收站（1）'));
        button('回收站（1）').click();
        await waitFor('恢复词条', () => find('[aria-label="恢复 傘"]'));
        find('[aria-label="恢复 傘"]').click();
        await waitFor(
          '验证恢复',
          async () => (await invoke('get_learning_home')).archived.length === 0,
        );
        button('今日计划').click();
        await waitFor(
          '准备制定计划',
          () => button('请洛琪希安排学习') && !button('请洛琪希安排学习').disabled,
        );
        button('请洛琪希安排学习').click();
        await waitFor('后台更新学习建议', () =>
          find('.lesson-note')?.textContent.includes('下一题练习'),
        );
        const suggested = await invoke('get_learning_home');
        requireState(
          suggested.plan.next[0] === '駅' && suggested.plan.guide.focus === 'reading',
          '后台建议没有改变练习顺序',
        );
        button('撤回建议').click();
        await waitFor('撤回建议', async () => !(await invoke('get_learning_home')).plan.guide);
        requireState(!(await invoke('toggle_study_enabled')), '未回到普通会话');
        const receipt = await invoke('send_text_message', {
          content: '在后台帮我整理周末读书计划',
        });
        requireState(
          receipt.session === 'main' && receipt.content.includes('后台'),
          '未收到后台回执',
        );
        await invoke('smoke_wait_for_worker');
        const foreground = await invoke('send_text_message', { content: '我刚泡了杯茶' });
        requireState(foreground.content === '泡好茶了呀。', '主会话在后台运行时未能独立响应');
        await waitFor('后台复核结束', async () =>
          (await invoke('list_agent_runs')).some(
            (job) => job.kind === 'general' && job.summary === '周末读书计划已经整理好。',
          ),
        );
        break;
      }
      case 'pet-menu':
        await waitFor('菜单', () => find('.pet-menu')?.textContent.includes('主动对话'));
        requireState(!button('快捷动作'), '无登记项时快捷入口仍在');
        await waitFor('菜单头型', () => find('.head-picker [data-head=hat][aria-pressed=true]'));
        for (const head of ['cat', 'bare', 'hat']) {
          find('.head-picker [data-head=' + head + ']').click();
          await waitFor('菜单即时换头 ' + head, async () =>
            find('.head-picker [data-head=' + head + '][aria-pressed=true]:enabled') &&
            (await invoke('get_settings')).pet_head === head);
        }
        await waitFor('快捷动作入口', () => button('快捷动作'));
        const menuRows = await invoke('list_quick_actions');
        requireState(
          menuRows.length === 1 &&
            Object.keys(menuRows[0]).sort().join(',') === 'icon,id,name,running',
          '菜单泄露不应获取的字段',
        );
        button('快捷动作').click();
        await waitFor('菜单动作', () => find('.quick-list button img')?.naturalWidth === 64);
        find('.quick-list button').click();
        await waitFor(
          '启动反馈和互斥',
          () =>
            find('.quick-list button')?.disabled &&
            find('.started')?.textContent.includes('已启动'),
        );
        await denied('run_local_action', { id: menuRows[0].id }, '正在运行');
        await invoke('plugin:window|set_size', {
          label,
          value: { Logical: { width: 210, height: 340 } },
        });
        await invoke('plugin:window|hide', { label });
        await waitBook(3);
        await waitFor('面板启动同步到菜单', () => find('.quick-list button')?.disabled);
        break;
      case 'history':
        await waitFor(
          '会话入库',
          async () => (await invoke('list_main_session_history', { limit: 10 })).length === 2,
        );
        focus();
        await waitFor('刷新历史', () => document.querySelectorAll('.history-row').length === 2);
        requireState(find('.history-list').textContent.includes(reply), '缺少回复');
        break;
      case 'todos':
        focus();
        await waitFor('读取待办', () => find('.todos-page .todo-empty'));
        break;
      case 'usage':
        focus();
        await waitFor('消耗统计', () => find('.usage-table .usage-total'));
        break;
      default:
        throw Error('缺少窗口验收 ' + label);
    }
  }
  try {
    await checkWindow();
    await invoke('smoke_report', { status: 'ok' });
  } catch (error) {
    await invoke('smoke_report', { status: String(error) });
  }
})();
