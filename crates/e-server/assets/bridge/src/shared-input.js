const MAX_ID_BYTES = 256

export function sharedInputCapability(agent) {
  return typeof agent.whenIdle === 'function' && typeof agent.inbox?.splice === 'function'
}

export function createSharedInput({ send, createUserMessage }) {
  const bindings = new WeakMap()

  function watch(ctx, conn) {
    const state = { requestId: 0, messageId: undefined }
    bindings.set(conn, state)
    const off = ctx.on('agent/inbox/inserted', ({ agent, message }) => {
      if (agent !== conn.agent || state.messageId === undefined || message.id !== state.messageId) return
      const messageId = state.messageId
      state.messageId = undefined
      send(conn.ws, { type: 'input-admitted', sessionId: agent.id, requestId: state.requestId, messageId })
    })
    return () => { bindings.delete(conn); off() }
  }

  function submit(conn, { sessionId, requestId, text }) {
    const state = bindings.get(conn)
    if (!state || sessionId !== conn.agent.id || !Number.isSafeInteger(requestId) || requestId <= state.requestId) return
    // This host cannot settle a whole ordinary follow-up. Do not admit another
    // attempt, even if the driver later reports idle.
    if (state.requestId !== 0 || conn.agent.status !== 'idle' || conn.agent.inbox?.hasPending === true) return
    if (typeof text !== 'string' || text.trim() === '' || /^[!/]/.test(text.trimStart())) return
    const message = createUserMessage({ content: [{ type: 'text', text }], source: { kind: 'user' } })
    state.requestId = requestId
    if (sharedInputCapability(conn.agent) && typeof message.id === 'string' && message.id.length > 0 && message.id.length <= MAX_ID_BYTES) {
      state.messageId = message.id
    }
    conn.agent.followup(message)
  }

  return { watch, submit }
}
