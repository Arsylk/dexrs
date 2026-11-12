.class public Lex/Ex;
.super Ljava/lang/Object;

.field public static final K:Ljava/lang/Class;
.field public static final L:Ljava/lang/String;

# K's value comes from a method declaring ClassNotFoundException, which <clinit> raises.
.method static constructor <clinit>()V
    .registers 1
    const-string v0, "java.lang.String"
    invoke-static {v0}, Ljava/lang/Class;->forName(Ljava/lang/String;)Ljava/lang/Class;
    move-result-object v0
    sput-object v0, Lex/Ex;->K:Ljava/lang/Class;
    const-string v0, "l"
    sput-object v0, Lex/Ex;->L:Ljava/lang/String;
    return-void
.end method
