// Puts the two databases of the data in DIR back to version 1: that version's saved schemas, with
// the rows that are there now. So the installer meets data which its program does change. Nothing
// may have them open. A step that renames, removes or converts what version 1 had says here how
// its rows go back (docs/design/next/data.md section 5).
// usage: node first.cjs DIR   (the saved schemas are beside it)
const { DatabaseSync } = require('node:sqlite')
const fs = require('node:fs')

process.chdir(process.argv[2])
for (const [schema, file] of [['main', 'workriver.sqlite'], ['output', 'output.sqlite']]) {
  const db = new DatabaseSync(`${file}.1`)
  db.exec(fs.readFileSync(`${__dirname}/${schema}-schema-1.sql`, 'utf8'))
  if (fs.existsSync(file)) {
    db.exec(`ATTACH '${file}' AS now`)
    for (const { name } of db.prepare("SELECT name FROM main.sqlite_schema WHERE type = 'table'").all()) {
      const columns = db.prepare('SELECT name FROM pragma_table_info(?)').all(name).map((c) => `"${c.name}"`).join()
      db.exec(`INSERT INTO main."${name}"(${columns}) SELECT ${columns} FROM now."${name}"`)
    }
    // Version 4 took the user off these cards.
    if (schema === 'main') db.exec("UPDATE main.message SET recipient = 'human' WHERE recipient IS NULL AND record_kind IN ('question', 'rules')")
  }
  db.exec("INSERT OR REPLACE INTO meta VALUES ('schema_version', '1')")
  db.close()
  for (const end of ['-wal', '-shm']) fs.rmSync(file + end, { force: true })
  fs.renameSync(`${file}.1`, file)
}
