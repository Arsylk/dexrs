.class public final Ls/K;
.super Ljava/lang/Object;
.source "K.java"

# A class whose <clinit> reads its own key table and scalar while it builds its other statics
# (docs/DEOBF.md §4.6, in-<clinit> reads): the facts give the value the simulation held at each
# read (EvalFacts::clinit_read), and what is computed from them folds.

.field static a:[J
.field static c:I
.field static d:I
.field static e:J

.method static constructor <clinit>()V
    .registers 8
    const/4 v0, 4
    new-array v0, v0, [J
    fill-array-data v0, :data
    sput-object v0, Ls/K;->a:[J
    # The table read and an element of it, nothing between: the element folds.
    sget-object v1, Ls/K;->a:[J
    const/4 v2, 2
    aget-wide v3, v1, v2
    long-to-int v3, v3
    xor-int/lit16 v3, v3, 0x55
    sput v3, Ls/K;->c:I
    # The scalar read: what is computed from it folds.
    sget v5, Ls/K;->c:I
    add-int/lit8 v5, v5, 1
    sput v5, Ls/K;->d:I
    # A store between the table's read and the element's: only the simulation's value at the
    # element read folds it.
    sget-object v1, Ls/K;->a:[J
    const-wide/16 v3, 7
    const/4 v2, 0
    aput-wide v3, v1, v2
    const/4 v2, 1
    aget-wide v3, v1, v2
    const-wide/16 v6, 3
    add-long v3, v3, v6
    sput-wide v3, Ls/K;->e:J
    return-void

    :data
    .array-data 8
        0x10
        0x20
        0x30
        0x40
    .end array-data
.end method
