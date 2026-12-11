export default defineEventHandler(async (event) => {
  const id = getRouterParam(event, 'id')
  return await callService('orders', `/order/${encodeURIComponent(id)}`)
})
