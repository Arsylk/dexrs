.class public final enum Lr8/N8;
.super Ljava/lang/Enum;

# An enum whose array another class reads (r8/NC.at: R8 inlined values() there), so the
# field must stay.

.field public static final enum A:Lr8/N8;
.field public static final enum B:Lr8/N8;
.field public static final synthetic l:[Lr8/N8;

.method public static constructor <clinit>()V
    .registers 4
    new-instance v0, Lr8/N8;
    const-string v1, "A"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lr8/N8;->A:Lr8/N8;
    new-instance v1, Lr8/N8;
    const-string v2, "B"
    const/4 v3, 0x1
    invoke-direct {v1, v2, v3}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lr8/N8;->B:Lr8/N8;
    filled-new-array {v0, v1}, [Lr8/N8;
    move-result-object v0
    sput-object v0, Lr8/N8;->l:[Lr8/N8;
    return-void
.end method
