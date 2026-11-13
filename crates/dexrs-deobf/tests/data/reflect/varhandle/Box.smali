# findVarHandle and findStaticVarHandle (DEOBF 4.3): resolved to Box.x and Box.S.
.class public final Lv/Box;
.super Ljava/lang/Object;

.field public x:I
.field static S:I
.field static R:I
.field static final T:[I

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x2
    new-array v0, v0, [I
    fill-array-data v0, :d
    sput-object v0, Lv/Box;->T:[I
    const/4 v1, 0x3
    sput v1, Lv/Box;->S:I
    const/4 v1, 0x4
    sput v1, Lv/Box;->R:I
    return-void
    :d
    .array-data 4
        0x1
        0x2
    .end array-data
.end method
