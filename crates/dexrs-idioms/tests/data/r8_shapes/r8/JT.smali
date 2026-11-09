.class public final enum Lr8/JT;
.super Ljava/lang/Enum;

# mobywatel androidx.datastore.preferences.protobuf.b0 (protobuf JavaType): d8 hoists the
# boxed defaults and the primitive class literals into registers it reuses through moves.

.field public static final enum d:Lr8/JT;
.field public static final enum e:Lr8/JT;
.field public static final enum f:Lr8/JT;
.field public static final enum g:Lr8/JT;
.field public static final enum h:Lr8/JT;
.field public static final enum j:Lr8/JT;
.field public static final enum k:Lr8/JT;
.field public static final enum l:Lr8/JT;
.field public static final enum m:Lr8/JT;
.field public static final enum n:Lr8/JT;
.field private static final synthetic p:[Lr8/JT;
# instance fields
.field private final a:Ljava/lang/Class;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
.end field
.field private final b:Ljava/lang/Class;
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
.end field
.field private final c:Ljava/lang/Object;
# direct methods
.method static constructor <clinit>()V
    .registers 21
    new-instance v0, Lr8/JT;
    const-class v4, Ljava/lang/Void;
    const/4 v5, 0x0
    const-string v1, "VOID"
    const/4 v2, 0x0
    const-class v3, Ljava/lang/Void;
    invoke-direct/range {v0 .. v5}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v0, Lr8/JT;->d:Lr8/JT;
    new-instance v1, Lr8/JT;
    invoke-static {v2}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;
    move-result-object v6
    const-string v2, "INT"
    const/4 v3, 0x1
    sget-object v4, Ljava/lang/Integer;->TYPE:Ljava/lang/Class;
    const-class v5, Ljava/lang/Integer;
    invoke-direct/range {v1 .. v6}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v1, Lr8/JT;->e:Lr8/JT;
    new-instance v2, Lr8/JT;
    const-wide/16 v5, 0x0
    invoke-static {v5, v6}, Ljava/lang/Long;->valueOf(J)Ljava/lang/Long;
    move-result-object v10
    const-string v6, "LONG"
    const/4 v7, 0x2
    sget-object v8, Ljava/lang/Long;->TYPE:Ljava/lang/Class;
    const-class v9, Ljava/lang/Long;
    move-object v5, v2
    invoke-direct/range {v5 .. v10}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v2, Lr8/JT;->f:Lr8/JT;
    new-instance v3, Lr8/JT;
    const/4 v5, 0x0
    invoke-static {v5}, Ljava/lang/Float;->valueOf(F)Ljava/lang/Float;
    move-result-object v10
    const-string v6, "FLOAT"
    const/4 v7, 0x3
    sget-object v8, Ljava/lang/Float;->TYPE:Ljava/lang/Class;
    const-class v9, Ljava/lang/Float;
    move-object v5, v3
    invoke-direct/range {v5 .. v10}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v3, Lr8/JT;->g:Lr8/JT;
    new-instance v5, Lr8/JT;
    const-wide/16 v6, 0x0
    invoke-static {v6, v7}, Ljava/lang/Double;->valueOf(D)Ljava/lang/Double;
    move-result-object v10
    const-string v6, "DOUBLE"
    const/4 v7, 0x4
    sget-object v8, Ljava/lang/Double;->TYPE:Ljava/lang/Class;
    const-class v9, Ljava/lang/Double;
    invoke-direct/range {v5 .. v10}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v5, Lr8/JT;->h:Lr8/JT;
    new-instance v6, Lr8/JT;
    const-class v10, Ljava/lang/Boolean;
    sget-object v11, Ljava/lang/Boolean;->FALSE:Ljava/lang/Boolean;
    const-string v7, "BOOLEAN"
    const/4 v8, 0x5
    sget-object v9, Ljava/lang/Boolean;->TYPE:Ljava/lang/Class;
    invoke-direct/range {v6 .. v11}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v6, Lr8/JT;->j:Lr8/JT;
    new-instance v7, Lr8/JT;
    const-class v11, Ljava/lang/String;
    const-string v12, ""
    const-string v8, "STRING"
    const/4 v9, 0x6
    const-class v10, Ljava/lang/String;
    invoke-direct/range {v7 .. v12}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    move-object v13, v7
    sput-object v13, Lr8/JT;->k:Lr8/JT;
    new-instance v7, Lr8/JT;
    const-class v11, Lr8/BS;
    sget-object v12, Lr8/BS;->b:Lr8/BS;
    const-string v8, "BYTE_STRING"
    const/4 v9, 0x7
    const-class v10, Lr8/BS;
    invoke-direct/range {v7 .. v12}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    move-object v14, v7
    sput-object v14, Lr8/JT;->l:Lr8/JT;
    new-instance v7, Lr8/JT;
    const-class v11, Ljava/lang/Integer;
    const/4 v12, 0x0
    const-string v8, "ENUM"
    const/16 v9, 0x8
    move-object v10, v4
    invoke-direct/range {v7 .. v12}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v7, Lr8/JT;->m:Lr8/JT;
    new-instance v9, Lr8/JT;
    const-class v19, Ljava/lang/Object;
    const/16 v20, 0x0
    const-string v16, "MESSAGE"
    const/16 v17, 0x9
    const-class v18, Ljava/lang/Object;
    move-object v15, v9
    invoke-direct/range {v15 .. v20}, Lr8/JT;-><init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    sput-object v9, Lr8/JT;->n:Lr8/JT;
    move-object v4, v5
    move-object v5, v6
    move-object v8, v7
    move-object v6, v13
    move-object v7, v14
    filled-new-array/range {v0 .. v9}, [Lr8/JT;
    move-result-object v0
    sput-object v0, Lr8/JT;->p:[Lr8/JT;
    return-void
.end method
.method private constructor <init>(Ljava/lang/String;ILjava/lang/Class;Ljava/lang/Class;Ljava/lang/Object;)V
    .registers 6
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "(",
            "Ljava/lang/Class<",
            "*>;",
            "Ljava/lang/Class<",
            "*>;",
            "Ljava/lang/Object;",
            ")V"
        }
    .end annotation
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    iput-object p3, p0, Lr8/JT;->a:Ljava/lang/Class;
    iput-object p4, p0, Lr8/JT;->b:Ljava/lang/Class;
    iput-object p5, p0, Lr8/JT;->c:Ljava/lang/Object;
    return-void
.end method
.method public static valueOf(Ljava/lang/String;)Lr8/JT;
    .registers 2
    const-class v0, Lr8/JT;
    invoke-static {v0, p0}, Ljava/lang/Enum;->valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;
    move-result-object p0
    check-cast p0, Lr8/JT;
    return-object p0
.end method
.method public static values()[Lr8/JT;
    .registers 1
    sget-object v0, Lr8/JT;->p:[Lr8/JT;
    invoke-virtual {v0}, [Lr8/JT;->clone()Ljava/lang/Object;
    move-result-object v0
    check-cast v0, [Lr8/JT;
    return-object v0
.end method
# virtual methods
.method public b()Ljava/lang/Class;
    .registers 2
    .annotation system Ldalvik/annotation/Signature;
        value = {
            "()",
            "Ljava/lang/Class<",
            "*>;"
        }
    .end annotation
    iget-object v0, p0, Lr8/JT;->b:Ljava/lang/Class;
    return-object v0
.end method
