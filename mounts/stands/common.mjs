import module from 'manifold-3d';
const api=await module();api.setup();
export const {Manifold:M,CrossSection:C}=api;
export const block=(x,y,z,dx,dy,dz)=>M.cube([dx,dy,dz]).translate([x,y,z]);
const stroke=(x,y,u,v)=>C.hull([C.circle(.52,16).translate([x,y]),C.circle(.52,16).translate([u,v])]);
function number(n){
 const chains=[
 [[[0,0],[3,0],[3,5],[0,5],[0,0]]],
 [[[.2,4.1],[1.6,5],[1.6,0]],[[.3,0],[2.9,0]]],
 [[[0,5],[3,5],[3,2.5],[0,2.5],[0,0],[3,0]]],
 [[[0,5],[3,5],[3,0],[0,0]],[[.4,2.5],[3,2.5]]],
 [[[0,5],[0,2.5],[3,2.5]],[[3,5],[3,0]]],
 [[[3,5],[0,5],[0,2.5],[3,2.5],[3,0],[0,0]]]
 ];
 return C.union(chains[n].flatMap(p=>p.slice(1).map(([x,y],j)=>stroke(...p[j],x,y))));
}
export function seatMark(i,halfGap){
 const label=C.union([number(i),number(0).translate([4.9,0])]).translate([-3.95,-2.5]);
 const tip=halfGap-1;
 const arrow=new C([[[-.85,4.1],[.85,4.1],[.85,tip-4],[3.1,tip-4],[0,tip],[-3.1,tip-4],[-.85,tip-4]]]);
 return C.union([label,arrow,arrow.mirror([0,1])]);
}
