// Widget pictures of Bubble, Comic, RPG, Terminal, Pixel, Sonnet, Live Chat
// and Crayon.
// Original vector art, CC0-1.0. Loaded by build.cjs, which names each output.
const TAU = Math.PI * 2, f1 = n => (+n).toFixed(1), mix = (a, b, t) => a + (b - a) * t;
const rnd = (i, s = 1) => { const x = Math.sin(i * 127.1 + s * 311.7) * 43758.5453; return x - Math.floor(x); };
const R = (x, y, w, h, f, o = '') => `<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="${f}" ${o}/>`;
// Pixel art: one string per row, one letter per colour.
const px = (rows, pal, s, x = 0, y = 0) => { const by = {}; rows.forEach((r, j) => { for (let i = 0; i < r.length;) { const c = r[i]; let n = i; while (n < r.length && r[n] == c) n++; if (pal[c]) (by[c] = by[c] || []).push(`M${x + i * s} ${y + j * s}h${(n - i) * s}v${s}h${-(n - i) * s}z`); i = n; } }); return Object.keys(by).map(c => `<path shape-rendering="crispEdges" d="${by[c].join('')}" fill="${pal[c]}"/>`).join(''); };
const DEFS = `<defs>
<linearGradient id="gel" x2="0" y2="1"><stop stop-color="#ffa9c9"/><stop offset=".5" stop-color="#ff7bab"/><stop offset="1" stop-color="#f2588f"/></linearGradient>
<filter id="am" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="1.6" result="b"/><feMerge><feMergeNode in="b"/><feMergeNode in="SourceGraphic"/></feMerge></filter>
<filter id="cut" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="1" dy="2.500" stdDeviation="1.800" flood-color="#5a4430" flood-opacity=".38"/></filter>
<filter id="wax" x="-10%" y="-10%" width="120%" height="120%"><feTurbulence type="fractalNoise" baseFrequency=".04" numOctaves="2" seed="4" result="n"/><feDisplacementMap in="SourceGraphic" in2="n" scale="4" xChannelSelector="R" yChannelSelector="G" result="d"/><feTurbulence type="fractalNoise" baseFrequency=".42 .5" numOctaves="2" seed="7"/><feColorMatrix values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 4.200 0 0 0 -1.050" result="t"/><feComposite in="d" in2="t" operator="in"/></filter>
</defs>`;

/* ---------- Bubble: a chat ---------- */
const PL = '#7a2e59', HT = 'M0 9C-3-3-20-3-20 11C-20 25-7 32 0 40C7 32 20 25 20 11C20-3 3-3 0 9Z';
const heart = (x, y, s, a = 0) => `<g transform="translate(${x} ${y}) rotate(${a}) scale(${s})"><path d="${HT}" fill="#fff" stroke="#fff" stroke-width="13" stroke-linejoin="round"/><path d="${HT}" fill="url(#gel)" stroke="${PL}" stroke-width="4" stroke-linejoin="round"/><path d="M-13 10Q-13 3-8 3" stroke="#fff" stroke-width="4" stroke-linecap="round" fill="none"/></g>`;
const chip = (x, y, w, h, side, r = 11) => {
  const x1 = x + w, y1 = y + h, pink = side == 'r';
  const t = pink ? `V${y1 - r}Q${x1} ${y1 - 3} ${x1 + 9} ${y1 + 4}Q${x1 - 4} ${y1 + 5} ${x1 - r + 2} ${y1}` : `V${y1 - r}Q${x1} ${y1} ${x1 - r} ${y1}`;
  const l = pink ? `H${x + r}Q${x} ${y1} ${x} ${y1 - r}` : `H${x + r - 2}Q${x + 4} ${y1 + 5} ${x - 9} ${y1 + 4}Q${x} ${y1 - 3} ${x} ${y1 - r}`;
  return `<path d="M${x + r} ${y}H${x1 - r}Q${x1} ${y} ${x1} ${y + r}${t}${l}V${y + r}Q${x} ${y} ${x + r} ${y}Z" fill="${pink ? 'url(#gel)' : '#fff'}" stroke="${PL}" stroke-width="2.6" stroke-linejoin="round"/>` + (pink ? `<path d="M${x + r - 2} ${y + 4.6}H${x + r + 12}" stroke="#fff" stroke-width="2.2" stroke-linecap="round" opacity=".75"/>` : '');
};
// Six messages, one 30 px row each; the right half holds the same rows while
// they are still being typed.
const thread = () => [['l', 62, 36], ['r', 50, 26], ['l', 74, 48], ['r', 66, 40], ['l', 50, 24], ['r', 44, 0]].map(([side, w, line], i) => {
  const y = i * 30 + 2, at = (o, w) => side == 'r' ? o + 106 - w : o + 12, c = side == 'r' ? '#fff' : '#d98cab';
  const text = line ? `<path d="M${at(0, w) + 13} ${y + 11.5}h${line}" stroke="${side == 'r' ? '#ffffffd0' : '#efa9c3'}" stroke-width="3.5" stroke-linecap="round"/>` : `<path transform="translate(${at(0, w) + w / 2} ${y + 5}) scale(.33)" d="${HT}" fill="#fff"/>`;
  return chip(at(0, w), y, w, 23, side) + text + chip(at(118, 52), y, 52, 23, side) + [-10, 0, 10].map(d => `<circle cx="${at(118, 52) + 26 + d}" cy="${y + 11.5}" r="3.2" fill="${c}"/>`).join('');
}).join('');
const bubble = {
  'bubble/thread': [0, 0, 236, 180, 3, thread],
  'bubble/heart': [-16, -10, 32, 32, 4, () => heart(0, 0, .42, 14)],
  // Tails carry the piece of outline they open.
  'bubble/tail_down': [-4, -3, 60, 30, 4, () => `<path d="M44 0L6 17Q16 6 14 0Z" transform="translate(5 6)" fill="#ffb3cf" stroke="#ffb3cf" stroke-width="3" stroke-linejoin="round"/><path d="M42-3L44 0L6 17Q16 6 14 0L16-3Z" fill="#ffe6f0"/><path d="M44 0L6 17Q16 6 14 0" fill="none" stroke="${PL}" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>`],
  'bubble/tail_left': [-18, -14, 24, 30, 4, () => `<path d="M3-9L0-10Q-4 2-15 5L0 12L3 11Z" fill="#fff1f6"/><path d="M0-10Q-4 2-15 5L0 12" fill="none" stroke="${PL}" stroke-width="3" stroke-linejoin="round" stroke-linecap="round"/>`],
  'bubble/tail_reply': [-18, -16, 34, 28, 4, () => `<path d="M0-10Q0-3 9 4Q-4 5-12 0" fill="none" stroke="#fff" stroke-width="9" stroke-linejoin="round" stroke-linecap="round"/><path d="M-18-16H0V-12Q0-3 9 4Q-4 5-12 0H-18Z" fill="#f2588f"/><path d="M0-16V-12Q0-3 9 4Q-4 5-12 0H-18" fill="none" stroke="${PL}" stroke-width="2.6" stroke-linejoin="round" stroke-linecap="round"/>`],
};
/* ---------- Comic: a page ---------- */
const sfx = (t, x, y, s, a, c, sk = -10) => `<g transform="translate(${x} ${y}) rotate(${a}) skewX(${sk})" font-family="Hiragino Sans" font-weight="900" font-size="${s}" stroke-linejoin="round"><text transform="translate(3 4)" stroke="#111" stroke-width="${s * .3}" fill="#111">${t}</text><text stroke="#fff" stroke-width="${s * .34}">${t}</text><text stroke="#111" stroke-width="${s * .18}">${t}</text><text fill="${c}">${t}</text></g>`;
const comic = {
  'comic/tick': [180, 2, 122, 122, 3, () => sfx('チク', 190, 64, 46, -9, '#fff') + sfx('タク', 204, 112, 34, -9, '#fff')],
  // Three rumbles, yellow above, black below for the last third.
  'comic/rumble': [0, 0, 240, 160, 3, () => ['#ffd400', '#111'].map((c, j) => [8, 12, 4].map((a, i) => sfx('ゴ', i * 80 + 16, j * 80 + 58, 48, a, c)).join('')).join('')],
  'comic/slash': [0, 0, 14, 40, 4, () => '<path d="M12 1L2 39" stroke="#111" stroke-width="3"/>'],
  // The cover's own frame, open in the middle.
  'comic/shot': [4, -2, 122, 128, 3, () => `<path fill-rule="evenodd" d="M19 14L121 9L109 117L15 120ZM21 16L105 12.500L95 105L17.500 107.500Z" fill="#111" stroke="none"/><path fill-rule="evenodd" d="M14 9L116 4L104 112L10 115ZM21 16L105 12.500L95 105L17.500 107.500Z" fill="#fff"/><path d="M21 16L105 12.500L95 105L17.500 107.500Z" fill="none" stroke="#111" stroke-width="2"/><path d="M14 9L116 4L104 112L10 115Z" fill="none" stroke="#111" stroke-width="3.500" stroke-linejoin="round"/>`],
};
/* ---------- RPG: a console game's menus ---------- */
const crystal=(v,x,y,s)=>{const W=19,H=40,rows=[],hw=j=>j<12?.6+j*.72:j>25?.6+(39-j)*.65:9;for(let j=0;j<H;j++){let r='';const h=Math.floor(hw(j)),on=j>=(1-v)*H;for(let i=0;i<W;i++){const u=i-9;if(Math.abs(u)>h){r+='.';continue}const edge=Math.abs(u)==h||j==0||j==39;const t=u/Math.max(h,1),k=j<12?0:j>25?2:1;let c=t<-.5?(k==1?'b':k?'c':'a'):t<.1?(k==1?'a':k?'a':'b'):t<.58?(k==1?'c':k?'c':'c'):'d';if(k==1&&(j==12||j==25))c='a';if(edge)c='o';if((u==-5&&j>13&&j<19)||(u==-4&&j==13))c='w';r+=on||edge?c:c.toUpperCase()}rows.push(r)}
 return px(rows,{o:'#04093c',w:'#fff',a:'#f4f8ff',b:'#c3d6ff',c:'#8fabfa',d:'#5f7ae0',A:'#4557b4',B:'#3a4aa3',C:'#303f92',D:'#26337f',W:'#7485d6',O:'#04093c'},s,x,y)};
const spark=(x,y,s,c='#fff')=>px(['..#..','..#..','#####','..#..','..#..'],{'#':c},s,x,y);
const night=(x,y)=>{const W=30,H=28,rows=[],S=[[4,5],[10,3],[6,14],[24,20],[13,23],[3,22],[26,4]];for(let j=0;j<H;j++){let r='';for(let i=0;i<W;i++){let c=j<9?'1':j<11?((i+j)%2?'1':'2'):j<18?'2':j<20?((i+j)%2?'2':'3'):'3';const a=(i-15.5)**2+(j-13.5)**2,b=(i-11.5)**2+(j-11)**2;if(a<64&&b>=50)c=a>50?'n':'m';if(S.some(p=>p[0]==i&&p[1]==j))c='s';r+=c}rows.push(r)}return px(rows,{1:'#0b1150',2:'#17237a',3:'#2a3a9e',m:'#ffe9a0',n:'#ffcf57',s:'#fff'},3,x,y)+spark(x+63,y+24,2)};
const rpg = {
  'rpg/night': [0, 0, 90, 84, 4, () => night(0, 0), 1],
  // Lit on the left, spent on the right; 27 by 40 cells each.
  'rpg/gem': [0, 0, 216, 160, 2, () => crystal(1, 16, 0, 4) + crystal(0, 124, 0, 4) + spark(2, 16, 2) + spark(94, 44, 2, '#bcd0ff') + spark(4, 104, 2, '#bcd0ff'), 1],
  'rpg/shard': [0, 0, 19, 40, 4, () => crystal(1, 0, 0, 1), 1],
  'rpg/coin': [0, 0, 30, 30, 4, () => px(['..oooooo..', '.oyyyyyyo.', 'oywyyyydyo', 'oywyooydyo', 'oywyoyydyo', 'oywyooydyo', 'oywyyyydyo', 'oyyyyyydyo', '.oyddddyo.', '..oooooo..'], { o: '#04093c', y: '#ffcf57', w: '#fff6cf', d: '#d98a1e' }, 3), 1],
  'rpg/cursor': [0, 0, 14, 14, 4, () => px(['oo....', 'owo...', 'owwo..', 'owwwo.', 'owwo..', 'owo...', 'oo....'], { o: '#04093c', w: '#ffcf57' }, 2), 1],
};

/* ---------- Terminal: programs on an amber tube ---------- */
const AM = '#ffb000';
const liss=(cx,cy,r)=>{const L=(a,b,p,n=360)=>{let d='';for(let i=0;i<=n;i++){const t=i/n*TAU;d+=(i?'L':'M')+f1(cx+Math.sin(a*t+p)*r*.8)+' '+f1(cy+Math.sin(b*t)*r*.8)}return d};let g='';for(let i=-4;i<5;i++)g+=`M${cx+i*r/4.6} ${cy-2.5}v5M${cx-2.5} ${cy+i*r/4.6}h5`;return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="#0a0500" stroke="#8a5800" stroke-width="1.500"/><path d="M${cx-r} ${cy}H${cx+r}M${cx} ${cy-r}V${cy+r}${g}" stroke="#8a5800" stroke-width=".7" opacity=".8"/><path d="${L(3,4,.5)}" stroke="${AM}" stroke-width="1" fill="none" opacity=".28"/><path d="${L(3,4,.62)}" stroke="#ffd98a" stroke-width="1.700" fill="none" filter="url(#am)"/>`};
const terminal = {
  'terminal/scope': [0, 0, 96, 96, 4, () => liss(48, 48, 46)],
  'terminal/spectrum': [0, 0, 144, 28, 3, () => { let s = ''; for (let i = 0; i < 24; i++) { const h = 1 + Math.floor((.35 + .65 * Math.abs(Math.sin(i * .55))) * rnd(i, 4) * 7); for (let k = 0; k < h; k++) s += R(i * 6, f1(24 - k * 3.4), 4, 2.2, AM); } return s; }, 1],
  // Viewfinder corners and scan lines over a 58 px picture.
  'terminal/finder': [0, 0, 74, 74, 4, () => { let s = ''; for (let y = 8; y < 66; y += 3) s += R(8, y, 58, 1.2, '#0a0500', 'opacity=".34"'); return s + `<path d="M8 1H1V14M8 73H1V60M66 1H73V14M66 73H73V60" stroke="${AM}" stroke-width="1.600" fill="none"/>`; }, 1],
};

/* ---------- Pixel: a four-shade handheld ---------- */
const G0 = '#0f380f', G1 = '#306230', G2 = '#8bac0f', G3 = '#9bbc0f';
const blk=(x,y,s,c=G2)=>R(x,y,s,s,G0)+R(x+1,y+1,s-2,s-2,c)+R(x+3,y+3,s-6,s-6,G0);
const blocks=(x,y,s=9)=>{const M=['...........','...........','...........','...........','..#.....#..','###..##.##.','####.##.###','####.######'],P=[[4,0],[5,0],[6,0],[5,1]],F=[[4,4],[5,4],[6,4]];const W=11*s,H=8*s;return `<g shape-rendering="crispEdges"><path d="M${x-6} ${y-6}h${W+12}v${H+12}h${-W-12}z" fill="${G2}" stroke="${G0}" stroke-width="3"/>${M.map((r,j)=>[...r].map((c,i)=>c=='#'?blk(x+i*s,y+j*s,s,G3):R(x+i*s+4,y+j*s+4,1,1,G1)).join('')).join('')}</g><g shape-rendering="crispEdges">${P.map(([i,j])=>blk(x+i*s,y+(j+1)*s,s,'#c4d94a')).join('')}</g>`};
const PH = ['.##...##.', '####.####', '#########', '#########', '.#######.', '..#####..', '...###...', '....#....'];
const pixel = {
  'pixel/well': [-8, -8, 103, 79, 4, () => blocks(0, 0, 8), 1],
  'pixel/bars': [0, 6, 108, 18, 4, () => { let s = ''; for (let i = 0; i < 12; i++) { const h = 1 + Math.floor(rnd(i, 9) * 4); for (let k = 0; k < h; k++) s += R(i * 9, 21 - k * 5, 6, 3, G1); } return s; }, 1],
  'pixel/heart': [0, 0, 27, 24, 4, () => px(PH, { '#': G0 }, 3) + px(['##', '#.'], { '#': G3 }, 3, 6, 6), 1],
};
/* ---------- Sonnet: Shakespeare's eighteenth, public domain ---------- */
const VERSE = ["Shall I compare thee to a summer’s day?", "Thou art more lovely and more temperate:", "Rough winds do shake the darling buds of May,", "And summer’s lease hath all too short a date;", "Sometime too hot the eye of heaven shines,", "And often is his gold complexion dimm’d;", "And every fair from fair sometime declines,", "By chance or nature’s changing course untrimm’d;", "But thy eternal summer shall not fade,", "Nor lose possession of that fair thou ow’st;", "Nor shall death brag thou wander’st in his shade,", "When in eternal lines to time thou grow’st:", "So long as men can breathe or eyes can see,", "So long lives this, and this gives life to thee."];
const hand = (t, y, s) => `<text x="6" y="${y}" font-family="Tangerine" font-weight="700" font-size="${s}" fill="#fff">${t}</text>`;
const sonnet = {
  // One 300 by 36 row a line, white on nothing: programs take it as a mask.
  'sonnet/verse': [0, 0, 300, 504, 2, () => VERSE.map((t, i) => hand(t, i * 36 + 25, 24)).join('')],
  'sonnet/vow': [0, 0, 408, 48, 2, () => hand(VERSE[13], 34, 37)],
};
/* ---------- Live chat: figures of the goal's bubble, one cell each ---------- */
const livechat = {
  'livechat/onair': [0, 0, 88, 42, 4, () => `<defs><linearGradient id="air" x2="1" y2="0"><stop stop-color="#ff5c7c"/><stop offset="1" stop-color="#ff8a5c"/></linearGradient><filter id="soft" x="-20%" y="-30%" width="140%" height="180%"><feDropShadow dx="0" dy="2" stdDeviation="2.5" flood-color="#1f2a36" flood-opacity=".22"/></filter></defs><rect x="8" y="6" width="72" height="28" rx="14" fill="url(#air)" stroke="#fff" stroke-width="3" filter="url(#soft)"/><circle cx="24.5" cy="20" r="3.8" fill="#fff"/><text x="35" y="25.2" font-family="Helvetica Neue, Arial, sans-serif" font-size="14" font-weight="700" letter-spacing=".6" fill="#fff">LIVE</text>`],
  'livechat/digits': [0, 0, 132, 16, 4, () => [...'0123456789%'].map((c, i) => `<text x="${i * 12 + .5}" y="12.5" font-family="Helvetica Neue, Arial, sans-serif" font-size="12.5" font-weight="700" fill="#fff">${c}</text>`).join('')],
};
/* ---------- Crayon: cut out and stuck on ---------- */
const crayon = (() => {
  const cl = v => Math.max(0, Math.min(1, v));
  const arc=(cx,cy,r,a,b)=>{if(b-a>TAU-.01)b=a+TAU-.01;const p=t=>`${f1(cx+Math.sin(t)*r)} ${f1(cy-Math.cos(t)*r)}`;return `M${p(a)}A${r} ${r} 0 ${b-a>Math.PI?1:0} 1 ${p(b)}`};
  const P0=(d,c,w,o='')=>`<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round" ${o}/>`;
  const W=(s)=>`<g filter="url(#wax)">${s}</g>`,Y='#e0a23a',G='#7f9f6b',RD='#c9705c',B='#6f97b8',PK='#e5a39a',V0='#9a86b8';
  const hand=(a,b,s=1,k=1.6)=>{const n=Math.max(2,Math.round(Math.hypot(b[0]-a[0],b[1]-a[1])/40));let d='';for(let i=0;i<=n;i++){const t=i/n;d+=(i?'L':'M')+f1(mix(a[0],b[0],t)+(rnd(i,s)-.5)*k)+' '+f1(mix(a[1],b[1],t)+(rnd(i,s+5)-.5)*k)}return d};
  const scrib=(x,y,w,h,c,sw=4,o='')=>{let d='',n=Math.round(w/(sw*.62));for(let i=0;i<=n;i++)d+=(i?'L':'M')+f1(x+w*i/n+(rnd(i,3)-.5)*2)+' '+f1((i%2?y+h:y)+(rnd(i,8)-.5)*4);return P0(d,c,sw,o)};
  const sunC=(x,y,r)=>{let o='',a='';for(let i=0;i<12;i++){const t=i/12*TAU,k=i%2?1.62:1.78;o+=`${i?'L':'M'}${f1(x+Math.cos(t-.16)*r*1.5)} ${f1(y+Math.sin(t-.16)*r*1.5)}L${f1(x+Math.cos(t)*r*(k+.24))} ${f1(y+Math.sin(t)*r*(k+.24))}`;a+=P0(`M${f1(x+Math.cos(t)*r*1.28)} ${f1(y+Math.sin(t)*r*1.28)}L${f1(x+Math.cos(t)*r*k)} ${f1(y+Math.sin(t)*r*k)}`,i%2?'#dd8a3c':Y,5)}return `<path d="${o}Z" fill="#fffdf6" stroke="#fffdf6" stroke-width="5" stroke-linejoin="round" filter="url(#cut)"/><clipPath id="snc"><circle cx="${x}" cy="${y}" r="${r}"/></clipPath>`+W(`<g clip-path="url(#snc)"><g transform="rotate(35 ${x} ${y})">${scrib(x-r,y-r,r*2,r*2,'#edb84e',6)}</g></g>`+P0(arc(x,y,r,0,TAU),Y,4)+a)+P0(`M${x-r*.4} ${y-r*.1}v.1M${x+r*.4} ${y-r*.1}v.1M${x-r*.3} ${y+r*.3}Q${x} ${y+r*.62} ${x+r*.3} ${y+r*.3}`,'#8a5a2a',3)};
  const cloud=(x,y,k)=>{const d=`M${-28} 14Q-40 12-37 0Q-34-10-23-8Q-20-22-5-21Q8-21 12-10Q26-14 31-3Q38 12 26 14Z`;return `<g transform="translate(${x} ${y}) scale(${k})"><path d="${d}" fill="#fffdf6" stroke="#fffdf6" stroke-width="9" stroke-linejoin="round" filter="url(#cut)"/>${W(P0(d,B,3.5)+P0('M-20 6Q-12 0-4 6M6 4Q14-2 21 5','#a9c3d8',3))}</g>`};
  const crownC=(x,y,k)=>{const d='M-24 12L-28-13L-13-1L0-20L13-1L28-13L24 12Z';return `<g transform="translate(${x} ${y}) rotate(-13) scale(${k})"><path d="${d}" fill="#fffdf6" stroke="#fffdf6" stroke-width="9" stroke-linejoin="round" filter="url(#cut)"/><clipPath id="crc"><path d="${d}"/></clipPath>${W(`<g clip-path="url(#crc)">${scrib(-30,-22,60,36,'#edb84e',6)}</g>`+P0(d,'#cf8a2c',3.5)+P0('M-12 5v.1M0 4v.1M12 5v.1',RD,6))}</g>`};
  const flw=(x,y,k,c)=>{let s='';for(let i=0;i<5;i++){const a=i/5*TAU;s+=`<circle cx="${f1(Math.cos(a)*7.5)}" cy="${f1(Math.sin(a)*7.5)}" r="6.500"/>`}return `<g transform="translate(${x} ${y}) scale(${k}) rotate(${x%60})"><g fill="#fffdf6" stroke="#fffdf6" stroke-width="6" filter="url(#cut)">${s}</g>${W(`<g fill="${c}">${s}</g>`)}<circle r="4.200" fill="${Y}"/></g>`};
  const note=(x,y,k,c,a)=>`<g transform="translate(${x} ${y}) scale(${k}) rotate(${a})">${P0('M-3 18V-16L17-21V12',c,4.5)}<ellipse cx="-9" cy="19" rx="7.500" ry="5.500" fill="${c}"/><ellipse cx="11" cy="13" rx="7.500" ry="5.500" fill="${c}"/></g>`;
  const cray=(x,y,c)=>`<g transform="translate(${x} ${y}) rotate(-38)"><path d="M0 0L11-6.500V6.500Z" fill="${c}"/><rect x="11" y="-8" width="38" height="16" rx="2.500" fill="${c}"/><rect x="17" y="-8" width="25" height="16" fill="#fff6e4" opacity=".55"/><path d="M20-8V8M39-8V8" stroke="#34251e" stroke-width="1.500" opacity=".55"/></g>`;
  const bow = [RD, '#dd8a3c', Y, G, B, V0], rows = (f, x) => bow.map((c, i) => f(66 - i * 7.8, c, x)).join('');
  return {
    'crayon/sunny': [194, -28, 118, 136, 3, () => sunC(256, 30, 28) + cloud(226, 82, .7)],
    // Six bands, and beside them what is left where one has been rubbed out.
    'crayon/bow': [0, 0, 304, 78, 3, () => W(rows((r, c) => P0(arc(76, 74, r, -Math.PI / 2, Math.PI / 2), c, 7.4) + P0(arc(76, 74, r + 1.5, -Math.PI / 2, Math.PI / 2), c, 3))) + rows(r => P0(arc(228, 74, r, -Math.PI / 2, Math.PI / 2), '#d8ccb8', 1.2, 'stroke-dasharray="3 4"'))],
    'crayon/clouds': [138, 128, 188, 46, 3, () => cloud(170, 154, .66) + cloud(286, 150, .82)],
    'crayon/crown': [12, -16, 62, 52, 3, () => crownC(43, 12, .86)],
    'crayon/ring': [10, 10, 88, 88, 3, () => W(P0(arc(54, 54, 34, .2, 6), RD, 4) + P0(arc(54, 54, 36.5, 1, 6.6), RD, 2.5))],
    'crayon/gold': [322, 30, 100, 46, 3, () => W(scrib(328, 36, 88, 34, '#f0c766', 6))],
    'crayon/frame': [8, 5, 114, 114, 3, () => W(P0(hand([17, 14], [114, 15], 3), G, 5) + P0(hand([114, 15], [113, 110], 4), Y, 5) + P0(hand([113, 110], [17, 109], 5), RD, 5) + P0(hand([17, 109], [17, 14], 6), B, 5))],
    'crayon/notes': [336, 6, 80, 62, 3, () => W(note(396, 38, .85, B, 8) + note(352, 30, .5, RD, -10))],
    // The goal's filling, and the crayon that lays it under it.
    'crayon/fill': [0, 0, 396, 74, 2, () => W(scrib(-4, 3, 404, 14, RD, 5)) + cray(4, 62, RD)],
    'crayon/flowers': [656, -8, 98, 56, 3, () => flw(676, 24, .95, PK) + flw(706, 10, .8, '#a9c3d8') + flw(734, 27, 1.05, '#edc06a')],
  };
})();
const JOBS = { ...livechat, ...crayon, ...sonnet, ...bubble, ...comic, ...rpg, ...terminal, ...pixel };
