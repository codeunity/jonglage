// Fall back to the original browser data until the first edit under the new name.
export function readSetting(key) {
  const legacy = key === 'camera' ? 'keep-up-camera' : 'keep-up.' + key
  return localStorage.getItem('jonglage.' + key) ?? localStorage.getItem(legacy)
}

export function writeSetting(key,value) {
  localStorage.setItem('jonglage.' + key,value)
}
