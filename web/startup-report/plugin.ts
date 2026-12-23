import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import type {Plugin} from 'vite';

const template=fileURLToPath(new URL('./template.html',import.meta.url));
function checkedVersion(version:string):string {
  if(!/^\d+\.\d+\.\d+(?:-[\w.-]+)?(?:\+[\w.-]+)?$/.test(version))throw new Error('Invalid startup report game version');
  return version;
}
export function renderStartupReport(version:string):string {
  const checked=checkedVersion(version);
  return readFileSync(template,'utf8').replaceAll('__NATURAL_CAUSES_VERSION__',()=>checked);
}

/** The report and early recorder receive the same package version as the game. */
export function startupReportPlugin(version:string):Plugin {
  checkedVersion(version);
  return {
    name:'natural-causes-startup-report',
    buildStart(){this.addWatchFile(template);},
    transformIndexHtml(){return [{tag:'meta',attrs:{name:'natural-causes-version',content:version},injectTo:'head-prepend' as const}];},
    generateBundle(){this.emitFile({type:'asset',fileName:'startup-report.html',source:renderStartupReport(version)});},
    configureServer(server){
      server.watcher.add(template);
      server.middlewares.use((request,response,next)=>{
        if(request.method!=='GET'&&request.method!=='HEAD'){next();return;}
        if(new URL(request.url??'/','http://localhost').pathname!=='/startup-report.html'){next();return;}
        try{response.writeHead(200,{'Content-Type':'text/html; charset=utf-8'});response.end(request.method==='HEAD'?undefined:renderStartupReport(version));}
        catch(error){next(error);}
      });
    },
  };
}
