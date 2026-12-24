// With REFRACT_DUMP=<dir>, records each packet a headless client receives (`c`) and sends (`s`) as
// `<state> <c|s> <hex>`, for oracle/check.ts to read back with the stock jar's codecs.
const { appendFileSync, writeFileSync } = require('node:fs')
const { join } = require('node:path')

module.exports = (client, version) => {
  const dir = process.env.REFRACT_DUMP
  if (!dir) return
  const file = join(dir, `${version}.dump`)
  writeFileSync(file, '')
  const set = client.setSerializer.bind(client)
  client.setSerializer = state => {
    set(state)
    const { deserializer, serializer } = client
    const parse = deserializer.parsePacketBuffer.bind(deserializer)
    deserializer.parsePacketBuffer = buffer => {
      appendFileSync(file, `${state} c ${buffer.toString('hex')}\n`)
      return parse(buffer)
    }
    const create = serializer.createPacketBuffer.bind(serializer)
    serializer.createPacketBuffer = packet => {
      const buffer = create(packet)
      appendFileSync(file, `${state} s ${buffer.toString('hex')}\n`)
      return buffer
    }
  }
}
