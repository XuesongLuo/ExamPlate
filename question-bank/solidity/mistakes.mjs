// Synthetic mutations and the zero-based rubric item each should miss.
export const mistakes={
 B037:['require(!seen[id]);','',3],
 B038:['length < 3','length <= 3',3],
 B039:['>= 60','> 60',3],
 B040:['<= budget','< budget',3],
 X009:['a[a.length - 1 - i]','a[i]',1],
 X010:['a.pop();','',2],
 X019:['for (uint','require(a.length>0); for (uint',3],
 X020:['require(!done[msg.sender][id]);','',3],
 X029:['n = 0;','n = 1;',3],
 X030:['b = new','require(a.length>0); b = new',3],
 X039:['data[id] = n;','require(n>0); data[id] = n;',3],
 X040:['if (r.accept','if (!r.accept',2]
}
