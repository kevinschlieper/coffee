#pragma once
#include <assert.h>
#include <pthread.h>
#include <stdbool.h>

// Host replacement for an RTOS blocking wait. The test only runs while
// the worker is parked. All decisions between waits are production code.
typedef struct {
    pthread_t thread;
    pthread_cond_t ready;
    pthread_mutex_t lock;
    void (*run)(void);
    unsigned event;
    bool stop, finished;
} replay_task_t;

static void *replay_entry(void *arg) {
    replay_task_t *task = (replay_task_t *)arg;
    task->run();
    assert(!pthread_mutex_lock(&task->lock));
    task->finished = true;
    assert(!pthread_cond_signal(&task->ready));
    assert(!pthread_mutex_unlock(&task->lock));
    return NULL;
}

static bool replay_park(replay_task_t *task, unsigned event) {
    assert(event && !pthread_mutex_lock(&task->lock));
    if (!task->stop) {
        task->event = event;
        assert(!pthread_cond_signal(&task->ready));
        while (task->event && !task->stop)
            assert(!pthread_cond_wait(&task->ready, &task->lock));
    }
    const bool resume = !task->stop;
    assert(!pthread_mutex_unlock(&task->lock));
    return resume;
}

static void replay_await(replay_task_t *task, unsigned expected) {
    while (!task->event && !task->finished)
        assert(!pthread_cond_wait(&task->ready, &task->lock));
    assert(!task->finished && task->event == expected);
    assert(!pthread_mutex_unlock(&task->lock));
}

static void replay_start(replay_task_t *task, void (*run)(void), unsigned expected) {
    task->run = run;
    task->event = 0;
    task->stop = task->finished = false;
    assert(!pthread_cond_init(&task->ready, NULL));
    assert(!pthread_mutex_init(&task->lock, NULL));
    assert(!pthread_mutex_lock(&task->lock));
    assert(!pthread_create(&task->thread, NULL, replay_entry, task));
    replay_await(task, expected);
}

static void replay_step(replay_task_t *task, unsigned expected) {
    assert(!pthread_mutex_lock(&task->lock));
    assert(task->event && !task->finished);
    task->event = 0;
    assert(!pthread_cond_signal(&task->ready));
    replay_await(task, expected);
}

static void replay_stop(replay_task_t *task) {
    assert(!pthread_mutex_lock(&task->lock));
    task->stop = true;
    assert(!pthread_cond_signal(&task->ready));
    assert(!pthread_mutex_unlock(&task->lock));
    assert(!pthread_join(task->thread, NULL));
    assert(task->finished);
    assert(!pthread_cond_destroy(&task->ready));
    assert(!pthread_mutex_destroy(&task->lock));
}
