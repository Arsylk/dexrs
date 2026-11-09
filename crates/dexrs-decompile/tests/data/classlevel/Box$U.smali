# Box$U: an enum R8 unboxed: its constants became int fields that keep ACC_ENUM, the class
# lost its own ACC_ENUM flag and superclass but keeps the enum flag of its InnerClass
# annotation (as hink's r3.p0$e and v3.z1$f, R8's ordinal switch-map holders, do). Its
# superclass is java.lang.Object, so it prints as an ordinary class: no enum, no class-level
# fallback, and the int fields are no constants.
.class public final Lt/Box$U;
.super Ljava/lang/Object;
.source "SourceFile"

.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lt/Box;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x4019
    name = "U"
.end annotation

.field public static final enum A:I = 0x1
.field public static final enum B:I = 0x2
.field private static final synthetic c:[I

.method static constructor <clinit>()V
    .registers 1
    const/4 v0, 0x2
    new-array v0, v0, [I
    fill-array-data v0, :data
    sput-object v0, Lt/Box$U;->c:[I
    return-void
    :data
    .array-data 4
        0x1
        0x2
    .end array-data
.end method
