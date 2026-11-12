.class public interface abstract Lbl/Ifc;
.super Ljava/lang/Object;

.field public static final A:Ljava/lang/String;
.field public static final B:Ljava/util/List;
.field public static final C:I

# R8 keeps calls whose results it discards between the stores. Log.peekIfc() reads A (stored)
# and B (not yet stored), so where it runs is observable.
.method static constructor <clinit>()V
    .registers 2
    const-string v0, "a"
    invoke-static {v0}, Lbl/Log;->make(Ljava/lang/String;)Ljava/lang/String;
    move-result-object v0
    sput-object v0, Lbl/Ifc;->A:Ljava/lang/String;
    invoke-static {}, Lbl/Log;->peekIfc()V
    new-instance v0, Ljava/util/ArrayList;
    invoke-direct {v0}, Ljava/util/ArrayList;-><init>()V
    sput-object v0, Lbl/Ifc;->B:Ljava/util/List;
    const-string v1, "c"
    invoke-static {v1}, Lbl/Log;->note(Ljava/lang/String;)V
    invoke-static {}, Lbl/Log;->count()I
    move-result v0
    sput v0, Lbl/Ifc;->C:I
    return-void
.end method
