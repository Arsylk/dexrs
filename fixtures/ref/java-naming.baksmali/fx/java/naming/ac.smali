.class Lfx/java/naming/ac;
.super Ljava/lang/Object;
.source "Locals.java"

# interfaces
.implements Ljava/lang/Runnable;


# instance fields
.field count:I


# direct methods
.method constructor <init>(I)V
    .registers 2
    .param p1, "count"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "count"
        }
    .end annotation

    .line 190
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 191
    iput p1, p0, Lfx/java/naming/ac;->count:I

    .line 192
    return-void
.end method


# virtual methods
.method public run()V
    .registers 2

    .line 196
    iget v0, p0, Lfx/java/naming/ac;->count:I

    add-int/lit8 v0, v0, 0x1

    iput v0, p0, Lfx/java/naming/ac;->count:I

    .line 197
    return-void
.end method
