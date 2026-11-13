# MethodHandles.Lookup's field search (DEOBF 4.3, 8.1): the statics live in Base and are
# looked up through Sub, which declares nothing (Android's findFieldOfType searches the
# class, then its superclasses).
.class public Lq/Base;
.super Ljava/lang/Object;

.field static S:I
.field static G:I
.field static K:I
.field static T:[I
.field static U:I

.method static constructor <clinit>()V
    .registers 2
    const/4 v0, 0x7
    sput v0, Lq/Base;->S:I
    const/4 v0, 0x6
    sput v0, Lq/Base;->G:I
    const/4 v0, 0x5
    sput v0, Lq/Base;->K:I
    const/4 v0, 0x4
    sput v0, Lq/Base;->U:I
    const/4 v0, 0x2
    new-array v0, v0, [I
    sput-object v0, Lq/Base;->T:[I
    return-void
.end method
