import {readFileSync} from 'node:fs';
import {expect,it} from 'vitest';
import {renderStartupReport,startupReportPlugin} from '../startup-report/plugin.js';

it('renders the report with the supplied package version and no game module',()=>{
  const html=renderStartupReport('2.3.4');
  expect(html).toContain('name="natural-causes-version" content="2.3.4"');
  expect(html).not.toContain('__NATURAL_CAUSES_VERSION__');
  expect(html).not.toMatch(/type="module"|<canvas|\.wasm/);
});

it('uses the same version for the game metadata and generated report',()=>{
  const version=JSON.parse(readFileSync(new URL('../package.json',import.meta.url),'utf8')).version;
  const plugin=startupReportPlugin(version),emitted:unknown[]=[];
  (plugin.generateBundle as Function).call({emitFile:(asset:unknown)=>emitted.push(asset)});
  expect(emitted).toEqual([{type:'asset',fileName:'startup-report.html',source:renderStartupReport(version)}]);
  expect((plugin.transformIndexHtml as Function)()).toEqual([
    {tag:'meta',attrs:{name:'natural-causes-version',content:version},injectTo:'head-prepend'},
  ]);
});

it('rejects version text that could inject markup or email headers',()=>{
  expect(()=>renderStartupReport('1.0.0\r\nBcc: x@example.test')).toThrow();
  expect(()=>renderStartupReport('<script>')).toThrow();
});

it('serves HEAD without a body and passes non-GET/HEAD requests to next',()=>{
  let middleware:((request:{method?:string;url?:string},response:{writeHead:(code:number,headers?:Record<string,string>)=>void;end:(body?:unknown)=>void},next:(error?:unknown)=>void)=>void)|undefined;
  const plugin=startupReportPlugin('2.3.4');
  (plugin.configureServer as Function)({
    watcher:{add:()=>{}},
    middlewares:{use:(fn:typeof middleware)=>{middleware=fn;}},
  });
  expect(middleware).toBeDefined();

  let status=0;
  let headers:Record<string,string>|undefined;
  let body:unknown='untouched';
  let nextCalled=false;
  middleware!({method:'HEAD',url:'/startup-report.html'},{
    writeHead:(code,value)=>{status=code;headers=value;},
    end:(chunk)=>{body=chunk;},
  },()=>{nextCalled=true;});
  expect(nextCalled).toBe(false);
  expect(status).toBe(200);
  expect(headers).toEqual({'Content-Type':'text/html; charset=utf-8'});
  expect(body).toBeUndefined();

  let postStatus=0;
  let postNext=false;
  middleware!({method:'POST',url:'/startup-report.html'},{
    writeHead:(code)=>{postStatus=code;},
    end:()=>{},
  },()=>{postNext=true;});
  expect(postNext).toBe(true);
  expect(postStatus).toBe(0);
});
