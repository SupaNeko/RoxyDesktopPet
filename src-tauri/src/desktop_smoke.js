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
  const deadline = Date.now() + (['pet', 'pet-controls'].includes(label) ? 135000 : 35000);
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
  async function checkReminder() {
    const send = (reminder) => invoke('smoke_pet_motion', { reminder });
    const open = (id) => find('.reminder-scroll[data-phase="open"] p')?.textContent === '临时消息 <b>' + id + '</b>';
    const replied = () => find('.speech-body p')?.textContent === '临时消息 <b>0</b>';
    await send(0);
    await waitFor('普通消息仍使用气泡', replied);
    await send(1);
    await send(1);
    await send(2);
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
      await waitFor('站立挥杖展开纸面', () => {
        const roll = find('.reminder-scroll[data-phase="opening"]');
        const percent = parseFloat(roll?.style.getPropertyValue('--shown'));
        return find('.pet canvas')?.dataset.pose === 'reminder' && percent > 5 && percent < 95;
      });
      requireState(!find('.reminder-scroll [data-interactive]'), '半开的纸卷挡住了鼠标');
    }
    await waitFor('到期提醒展开', () => open(1));
    requireState(!find('.speech-bubble'), '提醒和气泡同时显示');
    requireState(!find('.reminder-scroll b'), '提醒内容被当成网页');
    requireState(!find('.reminder-scroll').textContent.includes('読み上げ専用'), '提醒混入了语音稿');
    const count = find('.reminder-scroll .more')?.textContent;
    requireState(count?.includes('（2）'), '重复投递后应剩下一条提醒和一条聊天，实际为 ' + count);
    const hit = async (element) => {
      const box = element.getBoundingClientRect();
      const points = [[(box.left + box.width / 2) * devicePixelRatio,
        (box.top + box.height / 2) * devicePixelRatio]];
      return (await invoke('smoke_pet_motion', { points }))[0];
    };
    await waitFor('提醒的下一条可点', () => hit(find('.reminder-scroll .more')));
    const more = find('.reminder-scroll .more');
    more.click();
    more.click();
    await waitFor('第二张卷轴不被连点跳过', () => open(2));
    await waitFor('提醒的关闭按钮可点', () => hit(find('.reminder-scroll .close')));
    find('.reminder-scroll .close').click();
    await waitFor('关闭后恢复原消息和站姿', () => !find('.reminder-scroll') && replied() &&
      !find('.pet canvas').dataset.pose);
    find('.bubble-close').click();
    await waitFor('消息队列已清空', () => !find('.speech-bubble'));
  }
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
    if (label !== 'pet') {
      await denied('set_pet_controls', { request: null });
      await denied('dock_pet_for_peek');
      await denied('glide_pet', { delta: 1 });
    }
    if (label !== 'pet-controls') {
      await denied('get_pet_controls');
      await denied('set_pose_menu', { open: true });
      await denied('choose_pet_pose', { pose: 'reading' });
    }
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
        // 在魔法书试运行产生更多通知前验收独立队列，只模拟可见性，不显示测试窗口。
        {
          const previous = Object.getOwnPropertyDescriptor(document, 'hidden');
          Object.defineProperty(document, 'hidden', { configurable: true, value: false });
          document.dispatchEvent(new Event('visibilitychange'));
          try {
            await checkReminder();
          } finally {
            if (previous) Object.defineProperty(document, 'hidden', previous);
            else delete document.hidden;
            document.dispatchEvent(new Event('visibilitychange'));
          }
        }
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
          let alarm, returnAlarm, actionAlarm, readingAlarm, formAlarm;
          let startingReading = false;
          window.setTimeout = (fn, ms, ...args) => {
            const id = timer(fn, ms, ...args);
            if (ms >= 900000) {
              if (startingReading) readingAlarm = { id, fn, ms };
              else alarm = { id, fn, ms };
            }
            if (ms >= 360000 && ms <= 720000) actionAlarm = { id, fn };
            if (ms >= 20000 && ms <= 40000) returnAlarm = { id, fn };
            if (ms >= 90000 && ms <= 180000) formAlarm = { id, fn };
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
            await denied('glide_pet', { delta: 4 }, '步幅无效');
            requireState(await invoke('glide_pet', { delta: 1 }) === 'moved', '原生水平步进失败');
            const moved = await taskbar(false);
            requireState(moved.x === before.x + 1 && moved.anchor === before.edge &&
              moved.windowBottom === before.windowBottom, '滑动越过当前显示器任务栏');
            requireState(await invoke('glide_pet', { delta: -1 }) === 'moved', '原生反向步进失败');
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
            // 只改变隐藏测试页的可见性。让自动计时器在触发前正常注册，模拟用户开口使滑行暂停。
            const previousHidden = Object.getOwnPropertyDescriptor(document, 'hidden');
            Object.defineProperty(document, 'hidden', { configurable: true, value: false });
            document.dispatchEvent(new Event('visibilitychange'));
            returnAlarm = null;
            await invoke('smoke_pet_motion', { speaking: true });
            await invoke('smoke_pet_motion', { tapped: true });
            await waitFor('单击变成猫耳大头', () => pose('gliding') && canvas.dataset.head === 'cat');
            requireState(['left','right'].includes(canvas.dataset.direction), 'Q 版缺少朝向');
            await checkHits('Q 版', [[242, 500], [242, 575], [210, 180], [22, 404]], 'true,false,false,false');
            // 两个点都位于新耳廓内、原站姿耳朵之外。翻面或快速摆耳时也应可点击。
            const glideEars = [[124, 341], [360, 341]];
            await checkHits('大头专属双耳', glideEars, 'true,true');
            await selectHead('bare', 'gliding');
            await checkHits('大头摘耳恢复穿透', glideEars, 'false,false');
            await selectHead('cat', 'gliding');
            await checkHits('大头恢复双耳', glideEars, 'true,true');
            requireState((await taskbar(false)).center === before.center, '用户开口期间大头仍在移动');
            await invoke('smoke_pet_motion', { tapped: true });
            await waitFor('再次单击还原探头', () => pose('peeking') && !canvas.dataset.direction);
            formAlarm = null;
            await invoke('smoke_pet_motion', { speaking: false });
            let restingX = before.x;
            if (!reduced) {
              await waitFor('安排自动变身', () => formAlarm);
              clearTimeout(formAlarm.id);
              formAlarm.fn();
              await waitFor('自动切换至 Q 版', () => pose('gliding'));
              // 从挂载后的设置一直走到真实窗口位移。这里不直接调用 glide_pet，也不手动启用播放器。
              const sign = canvas.dataset.direction === 'right' ? 1 : -1;
              const origin = await taskbar(false);
              await new Promise(resolve => timer(resolve, 1850));
              const sliding = await taskbar(false);
              requireState(pose('gliding') && (sliding.center - origin.center) * sign >= 3,
                '自动移动开启后大头没有向面朝方向滑行');
              requireState(sliding.anchor === origin.edge && sliding.windowBottom === origin.windowBottom &&
                sliding.windowBottom <= sliding.screenBottom, '大头自主移动越过原屏幕任务栏');
              await invoke('smoke_pet_motion', { speaking: true });
              await new Promise(resolve => timer(resolve, 180));
              restingX = (await taskbar(false)).x;
              await new Promise(resolve => timer(resolve, 620));
              requireState((await taskbar(false)).x === restingX, '交互时大头没有停稳');
              await invoke('smoke_pet_motion', { speaking: false });
              await new Promise(resolve => timer(resolve, 1450));
              const resumed = await taskbar(false);
              requireState((resumed.x - restingX) * sign >= 2, '交互结束后大头没有继续滑行');
            }
            await invoke('smoke_pet_motion', { playing: true });
            await waitFor('朗读时抬头', () => pose('talking'));
            if (!reduced) restingX = (await taskbar(false)).x;
            if (previousHidden) Object.defineProperty(document, 'hidden', previousHidden);
            else delete document.hidden;
            document.dispatchEvent(new Event('visibilitychange'));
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
            requireState(restingX === after.x && before.windowBottom === after.windowBottom &&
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
            const startAction = async (name) => {
              await waitFor('安排站立小动作', () => actionAlarm && alarm);
              const next = actionAlarm;
              actionAlarm = null;
              clearTimeout(next.id);
              const random = Math.random;
              try {
                // 首次选择施法，之后靠正常的轮换规则进入看书。单独记录阅读到期的闹钟。
                Math.random = () => 0;
                startingReading = name === 'reading';
                readingAlarm = null;
                void next.fn();
              } finally {
                startingReading = false;
                Math.random = random;
              }
              await waitFor('加载站立动作 ' + name, () => pose(name));
            };
            const bookOpen = () => {
              const [r, , b, a] = ctx.getImageData(309, 404, 1, 1).data;
              return pose('reading') && a > 200 && b > r + 35 &&
                ctx.getImageData(438, 203, 1, 1).data[3] < 16;
            };
            const expectClose = async (reason) => {
              await waitFor(reason + '，合书后取回法杖', () =>
                pose('reading') && ctx.getImageData(438, 203, 1, 1).data[3] > 200);
              await waitFor(reason + '，恢复呼吸', () => !canvas.dataset.pose);
            };
            const interruptSpell = async () => {
              await startAction('spell');
              await invoke('smoke_pet_motion', { playing: true });
              await waitFor('朗读打断施法', () => !canvas.dataset.pose);
              await invoke('smoke_pet_motion', { playing: false });
            };
            try {
              setVisible(false);
              actionAlarm = null;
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
              await startAction('spell');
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
              await waitFor('施法结束恢复呼吸', () => !canvas.dataset.pose && actionAlarm);
              requireState(seatedAlarm === alarm, '施法重置了坐下时刻');
              const afterCast = await taskbar(false);
              if (beforeCast && afterCast)
                requireState(beforeCast.center === afterCast.center &&
                  beforeCast.windowBottom === afterCast.windowBottom &&
                  Math.abs(beforeCast.anchor - afterCast.anchor) <= 1, '放大施法画布导致脚底漂移');
              await startAction('reading');
              await selectHead('bare', 'reading');
              await selectHead('cat', 'reading');
              await selectHead('hat', 'reading');
              await waitFor('收杖后在胸前展开蓝书', bookOpen);
              await checkHits('看书时书封可点，原杖头位置可穿透',
                [[12, 14], [438, 203], [309, 404], [316, 342]], 'false,false,true,true');
              requireState(readingAlarm?.ms === 20 * 60_000, '阅读未按分钟独立计时');
              await invoke('smoke_pet_motion', { speaking: false, playing: true });
              await new Promise(resolve => timer(resolve, 3600));
              requireState(bookOpen() && !actionAlarm, '待听或桌宠朗读意外终止了阅读');
              await invoke('smoke_pet_motion', { playing: false });
              clearTimeout(readingAlarm.id);
              readingAlarm.fn();
              await expectClose('阅读到期');
              await waitFor('恢复坐下倒计时', () => actionAlarm && alarm !== seatedAlarm);
              requireState(alarm.ms <= seatedAlarm.ms && seatedAlarm.ms - alarm.ms < 45000,
                '收书后没有沿用剩余站立时间');
              const afterReading = await taskbar(false);
              if (beforeCast && afterReading)
                requireState(beforeCast.center === afterReading.center &&
                  beforeCast.windowBottom === afterReading.windowBottom &&
                  Math.abs(beforeCast.anchor - afterReading.anchor) <= 1, '看书前后脚底漂移');
              await interruptSpell();
              await startAction('reading');
              await waitFor('单击前展开书', bookOpen);
              await invoke('smoke_pet_motion', { tapped: true });
              await expectClose('用户单击');
              await interruptSpell();
              await startAction('reading');
              await waitFor('用户说话前展开书', bookOpen);
              await invoke('smoke_pet_motion', { speaking: true });
              await expectClose('用户开口');
              requireState(!actionAlarm, '用户说话时不应安排下一次待机动作');
              await invoke('smoke_pet_motion', { speaking: false });
              await interruptSpell();
              await startAction('reading');
              await invoke('smoke_pet_motion', { dragging: true });
              await waitFor('拖动打断看书', () => !canvas.dataset.pose);
              await drop(false);
            } finally {
              Storage.prototype.getItem = read;
              window.dispatchEvent(new Event('storage'));
              if (hidden) Object.defineProperty(document, 'hidden', hidden);
              else delete document.hidden;
              document.dispatchEvent(new Event('visibilitychange'));
            }
          }
          window.setTimeout = timer;
          // 桌宠和按钮使用两个隔离的 WebView。鼠标只在此处模拟，控制选择和姿势切换走生产 IPC。
          const hidden = Object.getOwnPropertyDescriptor(document, 'hidden');
          try {
            Object.defineProperty(document, 'hidden', { configurable: true, value: false });
            document.dispatchEvent(new Event('visibilitychange'));
            const overPet = () => invoke('smoke_pet_motion', { hovered: true });
            const width = innerWidth;
            const height = innerHeight;
            await overPet();
            await waitFor('按钮选择坐姿', () => pose('seated'));
            requireState(innerWidth === width && innerHeight === height, '独立按钮撑大了桌宠窗口');
            if (!reduced) {
              await overPet();
              await waitFor('菜单打瞌睡进入闭眼循环', () => pose('dozing') && canvas.dataset.phase === 'sleep');
              await selectHead('hat', 'dozing');
              await checkHits('睡眠', [[212, 377], [247, 526], [7, 31]], 'true,true,false');
              await selectHead('bare', 'dozing');
              await selectHead('cat', 'dozing');
              await invoke('smoke_pet_motion', { tapped: true });
              await waitFor('点醒进入惊醒段', () => canvas.dataset.phase === 'startle');
              await waitFor('点醒后回到坐姿', () => pose('seated') && !canvas.dataset.phase);
              await overPet();
              await waitFor('菜单伸懒腰', () => pose('stretching') && canvas.dataset.phase === 'stretch');
              await selectHead('hat', 'stretching');
              // 手抬到最高时，左拳遮住深色的前檐。摘帽后两只手仍能点击，收手后原处恢复穿透。
              await waitFor('拳头越过帽檐', () => pose('stretching') &&
                ctx.getImageData(55, 297, 1, 1).data[0] > 215 &&
                ctx.getImageData(334, 283, 1, 1).data[0] > 155);
              await selectHead('bare', 'stretching');
              const hands = [[61, 305], [334, 283], [238, 552], [8, 192]];
              await checkHits('伸展双手', hands, 'true,true,true,false');
              await waitFor('伸展完回到坐姿', () => pose('seated') && !canvas.dataset.phase);
              await checkHits('双手收回', hands, 'false,false,true,false');
              await selectHead('hat', 'seated');
              requireState(innerWidth === width && innerHeight === height, '坐姿小动作更改了桌宠窗口尺寸');
            }
            await overPet();
            await waitFor('手选坐着起身看书', () => pose('reading') &&
              ctx.getImageData(309, 404, 1, 1).data[3] > 200 &&
              ctx.getImageData(438, 203, 1, 1).data[3] < 16);
            await overPet();
            await waitFor('手选站立收书', () => !canvas.dataset.pose);
            if (monitor) {
              await invoke('smoke_taskbar', { align: false, restore: true });
              await new Promise(resolve => timer(resolve, 400));
              const original = await taskbar(false);
              requireState(original.anchor !== original.edge, '手选躲藏需要从未靠栏处开始');
              await overPet();
              await waitFor('手选躲进任务栏', () => pose('peeking'));
              const docked = await taskbar(false);
              requireState(original.center === docked.center && docked.anchor === docked.edge &&
                docked.windowBottom <= docked.screenBottom, '手选躲藏越屏或水平位置变化');
              await overPet();
              await waitFor('悬浮菜单变成 Q 版', () => pose('gliding'));
              await overPet();
              await waitFor('悬浮菜单变回探头', () => pose('peeking'));
              await overPet();
              await waitFor('从任务栏退出到站姿', () => !canvas.dataset.pose);
            }
            await stepBook(5);
          } finally {
            if (hidden) Object.defineProperty(document, 'hidden', hidden);
            else delete document.hidden;
            document.dispatchEvent(new Event('visibilitychange'));
          }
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
        const movement = Array.from(document.querySelectorAll('.option')).find(b =>
          b.textContent.includes('Q 版自动移动'));
        requireState(movement?.getAttribute('aria-pressed') === 'true', '未显示自动移动默认值');
        for (const enabled of [false, true]) {
          movement.click();
          await waitFor('切换自动移动 ' + enabled, () => movement.getAttribute('aria-pressed') === String(enabled));
          await waitFor('允许保存移动偏好', () => button('保存设置')?.disabled === false);
          button('保存设置').click();
          // 数据库先写入，Tauri 配置完成后设置页才解除禁用，必须等本次表单恢复才能点下一次。
          await Promise.resolve();
          await waitFor('保存自动移动偏好 ' + enabled, () => find('footer .success') && !find('fieldset').disabled);
          requireState((await invoke('get_settings')).pet_auto_move === enabled, '自动移动偏好没有写入');
        }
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
      case 'pet-controls': {
        const active = () => find('.pet-controls.visible');
        const headButton = () => find('.control.head');
        const hit = (x, y) => invoke('smoke_control_point', { x, y });
        await waitFor('鼠标触发独立按钮窗口', active);
        await denied('choose_pet_pose', { pose: 'standing' }, '展开动作菜单');
        const bounds = headButton().getBoundingClientRect();
        requireState(!(await hit(bounds.left + 1, bounds.top + 1)), '圆形按钮的透明边角遮住了桌面');
        requireState(await hit(bounds.left + 18, bounds.top + 18), '头饰按钮未命中');
        const initial = headButton().dataset.head;
        const nextHead = { hat: 'cat', cat: 'bare', bare: 'hat' };
        let current = initial;
        for (let n = 0; n < 3; n++) {
          current = nextHead[current];
          headButton().click();
          await waitFor('头饰轮换并保存 ' + current, async () =>
            headButton()?.dataset.head === current &&
            (await invoke('get_pet_controls'))?.head === current &&
            (await invoke('get_settings')).pet_head === current);
        }
        requireState(current === initial, '头饰未回到原档');
        const select = async (from, to) => {
          await waitFor('选择动作前当前姿势 ' + from, async () =>
            active() && (await invoke('get_pet_controls'))?.pose === from);
          const trigger = find('.control.motion');
          requireState(trigger.getAttribute('aria-expanded') === 'false', '二级菜单意外提前出现');
          const menu = find('.flyout').getBoundingClientRect();
          requireState(!(await hit(menu.left + 25, menu.top + 20)), '菜单收起后仍拦截鼠标');
          const icon = trigger.getBoundingClientRect();
          requireState(await hit(icon.left + 18, icon.top + 18), '未命中动作按钮');
          await waitFor('悬停时展开动作菜单', () => find('.flyout.expanded'));
          await waitFor('展开后菜单可点', () => hit(menu.left + 25, menu.top + 20));
          const list = Array.from(document.querySelectorAll('.choices button'));
          const docked = from === 'peeking' || from === 'gliding';
          const seated = ['seated', 'dozing', 'stretching'].includes(from);
          requireState(list.length === (docked ? 2 : seated ? 6 : 4) && list.find(b => b.getAttribute('aria-pressed') === 'true')
            ?.dataset.pose === from, '选中标记和当前动作不一致');
          if (docked) requireState(list.map(b => b.dataset.pose).join() === 'peeking,gliding',
            '任务栏形态选择不正确');
          const item = docked && to === 'standing' ? find('.exit-taskbar') : list.find(b => b.dataset.pose === to);
          requireState(item && !item.disabled, '目标动作不可选 ' + to);
          const box = item.getBoundingClientRect();
          requireState(box.left >= 0 && box.right <= innerWidth && box.bottom <= innerHeight,
            '动作菜单被独立窗口裁切');
          requireState(await hit(box.left + 16, box.top + box.height / 2), '动作行无法命中 ' + to);
          item.click();
          await waitFor('选定后收起独立按钮 ' + to, () => !active());
        };
        await select('standing', 'seated');
        if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
          await select('seated', 'dozing');
          await select('seated', 'stretching');
        }
        await select('seated', 'reading');
        await select('reading', 'standing');
        await waitFor('检查当前屏幕是否可以躲藏', async () => active() || (await stepBook()) >= 5);
        if (active()) {
          await select('standing', 'peeking');
          await select('peeking', 'gliding');
          await select('gliding', 'peeking');
          await select('peeking', 'standing');
        }
        await waitBook(5);
        break;
      }
      case 'pet-menu':
        await waitFor('菜单', () => find('.pet-menu')?.textContent.includes('主动对话'));
        requireState(!button('快捷动作'), '无登记项时快捷入口仍在');
        requireState(!find('.head-picker'), '右键菜单仍有旧头饰入口');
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
