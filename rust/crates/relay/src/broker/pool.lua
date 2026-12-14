-- One atomic transition on an ephemeral route. All keys use one hash tag.
-- Each leg owns a lease, a generation, an inbound count and an outbound
-- acknowledgement cursor. A peer may advance only its own cursors.
local lane, live, pending, challenge = unpack(KEYS)
local op = ARGV[1]
local t = redis.call('TIME')
local now = t[1] * 1000 + math.floor(t[2] / 1000)
local function get(k) return redis.call('HGET', lane, k) end
local function put(...) redis.call('HSET', lane, ...) end
local function count(k) return tonumber(get(k) or '0') end
local function wake(side) redis.call('PUBLISH', lane .. side, '1') end
local function remove()
    redis.call('DEL', lane)
    redis.call('ZREM', live, lane)
    wake('h')
    wake('p')
end
local function room(index)
    redis.call('ZREMRANGEBYSCORE', index, '-inf', now)
    return redis.call('ZCARD', index) < 1024
end
-- Reclaim even the capacity indexes once the last member expires.
local function track(index, deadline, key)
    redis.call('ZADD', index, deadline, key)
    local maximum = redis.call('ZREVRANGE', index, 0, 0, 'WITHSCORES')
    redis.call('PEXPIREAT', index, maximum[2])
end
local function save()
    local deadline = math.min(count('hUntil'), tonumber(get('pUntil') or get('hUntil')))
    if count('expiry') > 0 then deadline = math.min(deadline, count('expiry') * 1000) end
    redis.call('PEXPIREAT', lane, deadline)
    track(live, deadline, lane)
end
local binding = get('binding')
if op == 'challenge' then
    if not room(pending) then return {'full'} end
    redis.call('HSET', challenge, 'host', ARGV[2], 'expiry', ARGV[3], 'previous', binding or '')
    redis.call('PEXPIRE', challenge, 30000)
    track(pending, now + 30000, challenge)
    return {'ok'}
end
if op == 'host' then
    local host, expiry, previous = unpack(redis.call('HMGET', challenge, 'host', 'expiry', 'previous'))
    if not host or host ~= ARGV[2] or previous ~= (binding or '') then return {'missing'} end
    redis.call('DEL', challenge)
    redis.call('ZREM', pending, challenge)
    if expiry ~= '0' and tonumber(expiry) <= tonumber(t[1]) then return {'denied'} end
    if not room(live) and not binding then return {'full'} end
    if binding then remove() end
    put('binding', ARGV[3], 'host', host, 'expiry', expiry,
        'hKey', ARGV[4], 'hGen', ARGV[5], 'hUntil', now + ARGV[6])
    save()
    return {'ok', ARGV[3], 'h', '0'}
end
if not binding then
    -- An absent lane after grace cannot be recovered by retrying the key.
    if op == 'resume' then return {'denied'} end
    return {'missing'}
end
if op == 'locate' then
    if get('pKey') then return {'missing'} end
    return {'ok', binding}
end
if op == 'renew' then
    if binding ~= ARGV[2] or get('host') ~= ARGV[3] then return {'missing'} end
    if tonumber(ARGV[4]) <= count('expiry') then return {'denied'} end
    put('expiry', ARGV[4])
    save()
    return {'ok'}
end
if op == 'join' then
    if binding ~= ARGV[2] or get('pKey') then return {'missing'} end
    put('pKey', ARGV[3], 'pGen', ARGV[4], 'pUntil', now + ARGV[5])
    save()
    return {'ok', binding, 'p', '0'}
end

local function acknowledge(side, through)
    local first = count(side .. 'Ack')
    if through < first or through > count(side .. 'Offered') then return false end
    for i = first + 1, through do redis.call('HDEL', lane, side .. string.format('%.0f', i)) end
    put(side .. 'Ack', string.format('%.0f', through))
    return true
end
if op == 'resume' then
    local side
    if get('hKey') == ARGV[2] then side = 'h'
    elseif get('pKey') == ARGV[2] then side = 'p'
    else return {'denied'} end
    -- Fixed-width big-endian generations compare exactly, including above 2^53.
    if ARGV[3] <= get(side .. 'Gen') then return {'denied'} end
    local offset = tonumber(ARGV[4])
    if not acknowledge(side, offset) then return {'denied'} end
    put(side .. 'Gen', ARGV[3], side .. 'Offered', ARGV[4], side .. 'Until', now + ARGV[5])
    save()
    wake('h')
    wake('p')
    return {'ok', binding, side, get(side .. 'In') or '0'}
end

local side = ARGV[3]
local peer = side == 'h' and 'p' or 'h'
if binding ~= ARGV[2] or get(side .. 'Gen') ~= ARGV[4] then return {'stale'} end
if op == 'detach' then
    if ARGV[5] == '0' then remove()
    else
        put(side .. 'Until', now + ARGV[5])
        save()
    end
    return {'ok'}
end

-- Append and advance the accepted count together. A full queue withholds
-- credit while allowing the other direction to continue acknowledging.
local accepted = '0'
if ARGV[6] == 'ack' then
    if not acknowledge(side, count(side .. 'Ack') + 1) then return {'denied'} end
    wake(peer)
elseif ARGV[6] == 'data' then
    local last = count(side .. 'In')
    if last - count(peer .. 'Ack') < tonumber(ARGV[8]) then
        if last >= 9007199254740991 then return {'denied'} end
        local seq = redis.call('HINCRBY', lane, side .. 'In', 1)
        put(peer .. string.format('%.0f', seq), ARGV[7])
        accepted = '1'
        wake(peer)
    end
end
put(side .. 'Until', now + ARGV[5])
save()
local result = {'ok', accepted}
local offered = count(side .. 'Offered')
local last = math.min(count(peer .. 'In'), offered + tonumber(ARGV[9]))
if last > offered then
    for i = offered + 1, last do
        local frame = get(side .. string.format('%.0f', i))
        if not frame then return {'denied'} end
        table.insert(result, frame)
    end
    put(side .. 'Offered', string.format('%.0f', last))
end
return result
