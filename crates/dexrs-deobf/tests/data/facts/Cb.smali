# A framework callback reached from <clinit> (DEOBF 4.2): Collections.sort on a list the
# evaluator does not model may call back into any override of a framework method.
.class public final Lf/Cb;
.super Ljava/lang/Object;

.field static V:I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 2
    sput v0, Lf/Cb;->V:I
    invoke-static {}, Lf/Cb;->go()V
    return-void
.end method

.method static go()V
    .registers 1
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    invoke-static {v0}, Ljava/util/Collections;->sort(Ljava/util/List;)V
    return-void
.end method
