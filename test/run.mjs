import {chromium} from 'playwright-core';
import {writeFileSync} from 'fs';
const step=process.argv[2]; let b;
for(let i=0;i<12&&!b;i++){ try{ b=await chromium.connectOverCDP('http://127.0.0.1:9222'); }catch{ await new Promise(r=>setTimeout(r,1000)); } }
if(!b) {console.log('no debugging port'); process.exit(1)};
const p=b.contexts()[0].pages()[0];
if(step==='click'){ const u=p.locator('.top button',{hasText:'Update to 0.7.1'}); await u.waitFor({timeout:20000}); await p.screenshot({path:'out/1-before.png'}); console.log('button:',await u.innerText()); await u.click(); try{ await p.screenshot({path:'out/2-during.png',timeout:3000}); console.log('page:',await p.locator('.upd').innerText({timeout:1000})); }catch(e){ console.log('closed quickly'); } }
if(step==='after'){ const t=p.locator('.toast'); try{ await t.waitFor({timeout:6000}); console.log('toast:',await t.innerText()); }catch{ console.log('toast: none seen'); } await p.screenshot({path:'out/3-after.png'}); console.log('update button:',await p.locator('.top button',{hasText:'Update to'}).count(),'| shelves:',(await p.locator('.cab').first().innerText()).slice(0,80).replace(/\n+/g,' ')); }
process.exit(0);
