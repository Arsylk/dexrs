.class public final enum Lr8/N7;
.super Ljava/lang/Enum;

# R8 with access modification (chatgpt sez, mbank m61.b): the list of kotlinc's $ENTRIES is
# created in place, r8/EW keeps the array in a public final field behind a renamed null
# check, the constructor takes the ordinal before the name, and a call computes an argument
# before each constant, one value shared.

.field public static final enum X:Lr8/N7;
.field public static final enum Y:Lr8/N7;
.field public static final synthetic l:[Lr8/N7;
.field public static final synthetic m:Lr8/EW;
.field public final v:Ljava/lang/String;
.field public final n:Ljava/lang/Integer;

.method public static constructor <clinit>()V
    .registers 7
    const/4 v5, 0x5
    invoke-static {v5}, Lr8/NC;->v(I)Ljava/lang/String;
    move-result-object v3
    sget-object v4, Lr8/NC;->K:Ljava/lang/Integer;
    new-instance v0, Lr8/N7;
    const-string v1, "First"
    const/4 v2, 0x0
    invoke-direct {v0, v2, v1, v3, v4}, Lr8/N7;-><init>(ILjava/lang/String;Ljava/lang/String;Ljava/lang/Integer;)V
    sput-object v0, Lr8/N7;->X:Lr8/N7;
    const/4 v5, 0x6
    invoke-static {v5}, Lr8/NC;->v(I)Ljava/lang/String;
    move-result-object v3
    new-instance v1, Lr8/N7;
    const-string v2, "Second"
    const/4 v5, 0x1
    invoke-direct {v1, v5, v2, v3, v4}, Lr8/N7;-><init>(ILjava/lang/String;Ljava/lang/String;Ljava/lang/Integer;)V
    sput-object v1, Lr8/N7;->Y:Lr8/N7;
    filled-new-array {v0, v1}, [Lr8/N7;
    move-result-object v0
    sput-object v0, Lr8/N7;->l:[Lr8/N7;
    new-instance v1, Lr8/EW;
    invoke-direct {v1, v0}, Lr8/EW;-><init>([Ljava/lang/Enum;)V
    sput-object v1, Lr8/N7;->m:Lr8/EW;
    return-void
.end method

.method public constructor <init>(ILjava/lang/String;Ljava/lang/String;Ljava/lang/Integer;)V
    .registers 5
    invoke-direct {p0, p2, p1}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/N7;->v:Ljava/lang/String;
    iput-object p4, p0, Lr8/N7;->n:Ljava/lang/Integer;
    return-void
.end method

.method public static valueOf(Ljava/lang/String;)Lr8/N7;
    .registers 2
    const-class v0, Lr8/N7;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object p0
    check-cast p0, Lr8/N7;
    return-object p0
.end method

.method public static values()[Lr8/N7;
    .registers 1
    sget-object v0, Lr8/N7;->l:[Lr8/N7;
    invoke-virtual {v0}, Ljava/lang/Object;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/N7;
    return-object v0
.end method
