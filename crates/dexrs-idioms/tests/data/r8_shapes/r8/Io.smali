.class public Lr8/Io;
.super Ljava/lang/Object;

.field public static final a:Ljava/lang/Object;
.field public static final b:Ljava/lang/Object;
.field public static final c:Ljava/lang/Object;

.method public static load()Ljava/lang/Object;
    .registers 1
    .annotation system Ldalvik/annotation/Throws;
        value = {
            Ljava/io/IOException;
        }
    .end annotation
    new-instance v0, Ljava/io/IOException;
    invoke-direct {v0}, Ljava/io/IOException;-><init>()V
    throw v0
.end method

.method static constructor <clinit>()V
    .registers 1
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V
    sput-object v0, Lr8/Io;->a:Ljava/lang/Object;
    invoke-static {}, Lr8/Io;->load()Ljava/lang/Object;
    move-result-object v0
    sput-object v0, Lr8/Io;->b:Ljava/lang/Object;
    new-instance v0, Ljava/lang/Object;
    invoke-direct {v0}, Ljava/lang/Object;-><init>()V
    sput-object v0, Lr8/Io;->c:Ljava/lang/Object;
    return-void
.end method
