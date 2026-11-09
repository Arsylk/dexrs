.class public final Lr8/W0;
.super Ljava/lang/Object;

# mobywatel androidx.lifecycle.w0.<init>(y0) (ViewModelProvider): one statement reads the
# Kotlin object J7.a, which two argument computations use; the others compute one argument
# each.

.field public final a:Ljava/lang/Object;
.field public final b:Ljava/lang/String;
.field public final c:Ljava/lang/Integer;

.method public constructor <init>(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/Integer;)V
    .registers 4
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/W0;->a:Ljava/lang/Object;
    iput-object p2, p0, Lr8/W0;->b:Ljava/lang/String;
    iput-object p3, p0, Lr8/W0;->c:Ljava/lang/Integer;
    return-void
.end method

.method public constructor <init>(Ljava/util/List;)V
    .registers 5
    invoke-interface {p1}, Ljava/util/List;->iterator()Ljava/util/Iterator;
    move-result-object v0
    sget-object v1, Lr8/J7;->a:Lr8/J7;
    invoke-virtual {v1, p1}, Lr8/J7;->d(Ljava/util/List;)Ljava/lang/String;
    move-result-object v2
    invoke-virtual {v1, p1}, Lr8/J7;->c(Ljava/util/List;)Ljava/lang/Integer;
    move-result-object p1
    invoke-direct {p0, v0, v2, p1}, Lr8/W0;-><init>(Ljava/lang/Object;Ljava/lang/String;Ljava/lang/Integer;)V
    return-void
.end method
