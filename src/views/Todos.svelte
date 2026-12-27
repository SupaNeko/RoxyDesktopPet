<script lang="ts">
  import { onWindowActive } from '../lib/window';
  import { onMount } from 'svelte';
  import { ListTodo, Trash2 } from 'lucide-svelte';
  import { listTodos, deleteTodo } from '../lib/api';
  import { errorText, formatDue, formatRepeat } from '../lib/format';
  import { latestRead, subscriptionScope } from '../lib/events';
  import type { Todo } from '../lib/types';

  let todos = $state<Todo[]>([]);
  let loading = $state(true);
  let deleting = $state('');
  let error = $state('');
  let now = $state(Date.now());
  function fail(e: unknown) {
    error = errorText(e);
    loading = false;
  }
  const reload = latestRead(
    listTodos,
    (items) => {
      todos = items;
      loading = false;
      error = '';
      now = Date.now();
    },
    fail,
  );
  onMount(() => {
    const events = subscriptionScope(fail);
    events.on('todos-changed', reload);
    const stop = onWindowActive(reload);
    return () => {
      stop();
      events.close();
    };
  });

  async function removeTodo(id: string) {
    if (deleting) return;
    deleting = id;
    try {
      await deleteTodo(id);
      await reload();
    } catch (e) {
      fail(e);
    } finally {
      deleting = '';
    }
  }
</script>

<main class="page todos-page">
  <header>
    <h1>待办提醒</h1>
    <small>{todos.length} 项未完成</small>
  </header>
  {#if error}<p role="alert" class="error">{error}</p>{:else if loading}<p class="note">
      正在读取待办…
    </p>{:else if todos.length === 0}<div class="todo-empty">
      <ListTodo size={30} /><strong>目前没有待办</strong><span>对桌宠说“提醒我……”即可创建。</span>
    </div>{:else}
    <div class="todo-list">
      {#each todos as todo (todo.id)}<article class:overdue={todo.due_at_utc < now}>
          <i></i>
          <div>
            <strong>{todo.title}</strong><span
              >{formatDue(todo.due_at_utc)} · {todo.timezone}{#if todo.repeat_interval_minutes}
                · <em class="repeat-badge">{formatRepeat(todo.repeat_interval_minutes)}</em
                >{/if}</span
            >
          </div>
          <button
            class="todo-delete"
            disabled={!!deleting}
            aria-label={'删除待办 ' + todo.title}
            title="删除"
            onclick={() => removeTodo(todo.id)}><Trash2 size={14} /></button
          >
        </article>{/each}
    </div>
  {/if}
</main>

<style>
  .todo-list {
    display: grid;
    gap: 9px;
  }
  .todo-list article {
    display: flex;
    gap: 11px;
    align-items: flex-start;
    padding: 13px;
    border: 1px solid #ded2c4;
    border-radius: 11px;
    background: #fffaf3;
  }
  .todo-list article > i {
    flex: 0 0 auto;
    width: 9px;
    height: 9px;
    margin-top: 5px;
    border: 2px solid #a87861;
    border-radius: 50%;
  }
  .todo-list article.overdue > i {
    border-color: #c45e50;
    background: #c45e50;
  }
  .todo-list article div {
    display: grid;
    gap: 4px;
  }
  .todo-list article strong {
    font-size: 13px;
    line-height: 1.45;
  }
  .todo-list article span {
    color: #81766b;
    font-size: 11px;
  }
  .todo-list article {
    align-items: center;
  }
  .todo-list article div {
    flex: 1;
    min-width: 0;
  }
  .todo-delete {
    flex: 0 0 auto;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    border: 0;
    border-radius: 7px;
    color: #9a8c7d;
    background: transparent;
    cursor: pointer;
  }
  .todo-delete:hover {
    color: #b0493f;
    background: #f3e4de;
  }
  .repeat-badge {
    color: #8d563f;
    font-style: normal;
  }
</style>
